//! Generational dense slot table for Node host handles.
//!
//! Replaces per-module `HashMap<u64, T>` + `next_id` counters with O(1) flat array indexing,
//! ABA stale-handle rejection, bounded slot reuse, and IEEE-754 `f64`-exact 52-bit handles.

mod map;
pub(crate) use map::HandleMap;

/// Bits reserved for the dense slot index (up to 16,777,216 live handles).
const INDEX_BITS: u32 = 24;
/// Mask selecting the low `INDEX_BITS` slot index.
const INDEX_MASK: u64 = (1u64 << INDEX_BITS) - 1;
/// Bits reserved for the per-slot generation (`INDEX_BITS + GENERATION_BITS == 52 <= 53`,
/// so every minted handle round-trips losslessly through a JavaScript `f64` Number).
const GENERATION_BITS: u32 = 28;
/// Largest valid generation; after reaching it, a freed slot retires permanently rather than
/// wrapping and risking ABA aliasing.
const MAX_GENERATION: u32 = (1u32 << GENERATION_BITS) - 1;
/// Initial generation of every fresh slot: non-zero so handle `0` is never issued.
pub(super) const FIRST_GENERATION: u32 = 1;
/// Generation of a permanently retired slot.
const RETIRED_GENERATION: u32 = 0;

#[derive(Clone, Debug)]
enum SlotState<T> {
    Vacant,
    Reserved,
    Occupied(T),
}

#[derive(Clone, Debug)]
struct Slot<T> {
    generation: u32,
    state: SlotState<T>,
}

/// Dense generational slab keyed by opaque 52-bit `u64` handles.
#[derive(Clone, Debug)]
pub(crate) struct HandleTable<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
    len: usize,
}

impl<T> Default for HandleTable<T> {
    fn default() -> Self {
        Self::new()
    }
}

pub(super) const fn pack(index: u32, generation: u32) -> u64 {
    ((generation as u64) << INDEX_BITS) | (index as u64)
}

#[cfg(test)]
pub(crate) const fn test_handle(index: u32) -> u64 {
    pack(index, FIRST_GENERATION)
}

pub(super) fn unpack(handle: u64) -> Option<(usize, u32)> {
    let index = (handle & INDEX_MASK) as usize;
    let gen_raw = handle >> INDEX_BITS;
    if gen_raw == u64::from(RETIRED_GENERATION) || gen_raw > u64::from(MAX_GENERATION) {
        return None;
    }
    Some((index, gen_raw as u32))
}

impl<T> SlotState<T> {
    fn occupied(&self) -> Option<&T> {
        match self {
            Self::Occupied(value) => Some(value),
            Self::Vacant | Self::Reserved => None,
        }
    }

    fn occupied_mut(&mut self) -> Option<&mut T> {
        match self {
            Self::Occupied(value) => Some(value),
            Self::Vacant | Self::Reserved => None,
        }
    }

    fn into_occupied(self) -> Option<T> {
        match self {
            Self::Occupied(value) => Some(value),
            Self::Vacant | Self::Reserved => None,
        }
    }
}

fn retire_or_free<T>(slot: &mut Slot<T>, index: usize, free: &mut Vec<u32>) {
    slot.state = SlotState::Vacant;
    if slot.generation < MAX_GENERATION {
        slot.generation += 1;
        free.push(index as u32);
    } else {
        slot.generation = RETIRED_GENERATION;
    }
}

impl<T> HandleTable<T> {
    pub(crate) fn new() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            len: 0,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn matching_index(&self, handle: u64) -> Option<usize> {
        let (index, generation) = unpack(handle)?;
        let slot = self.slots.get(index)?;
        (slot.generation == generation).then_some(index)
    }

    /// Reserves a slot and returns its generational handle without inserting a value yet.
    pub(crate) fn reserve(&mut self) -> Option<u64> {
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.state = SlotState::Reserved;
            return Some(pack(index, slot.generation));
        }
        let count = self.slots.len();
        if (count as u64) > INDEX_MASK {
            return None;
        }
        self.slots.push(Slot {
            generation: FIRST_GENERATION,
            state: SlotState::Reserved,
        });
        Some(pack(count as u32, FIRST_GENERATION))
    }

    /// Completes a prior [`Self::reserve`] by storing `value` in the reserved slot.
    pub(crate) fn insert_reserved(&mut self, handle: u64, value: T) {
        let (index, generation) = unpack(handle).expect("valid reserved handle");
        let slot = &mut self.slots[index];
        assert_eq!(slot.generation, generation);
        assert!(matches!(slot.state, SlotState::Reserved));
        slot.state = SlotState::Occupied(value);
        self.len += 1;
    }

    /// Cancels a prior [`Self::reserve`] if initialization failed before [`Self::insert_reserved`].
    pub(crate) fn cancel_reserved(&mut self, handle: u64) {
        let Some(index) = self.matching_index(handle) else {
            return;
        };
        let slot = &mut self.slots[index];
        if matches!(slot.state, SlotState::Reserved) {
            retire_or_free(slot, index, &mut self.free);
        }
    }

    pub(crate) fn try_insert(&mut self, value: T) -> Option<u64> {
        let handle = self.reserve()?;
        self.insert_reserved(handle, value);
        Some(handle)
    }

    pub(crate) fn insert(&mut self, value: T) -> u64 {
        self.try_insert(value)
            .expect("handle table index space exhausted")
    }

    pub(crate) fn get(&self, handle: u64) -> Option<&T> {
        let index = self.matching_index(handle)?;
        self.slots[index].state.occupied()
    }

    pub(crate) fn get_mut(&mut self, handle: u64) -> Option<&mut T> {
        let index = self.matching_index(handle)?;
        self.slots[index].state.occupied_mut()
    }

    /// Replaces an occupied handle's value in place without changing its handle or generation, or
    /// removes and retires it when `step` returns `None`. Returns `None` if `handle` is not occupied.
    pub(crate) fn transition<R>(
        &mut self,
        handle: u64,
        step: impl FnOnce(T) -> (Option<T>, R),
    ) -> Option<R> {
        let index = self.matching_index(handle)?;
        if !matches!(self.slots[index].state, SlotState::Occupied(_)) {
            return None;
        }
        let value = std::mem::replace(&mut self.slots[index].state, SlotState::Reserved)
            .into_occupied()
            .expect("checked occupied slot");
        let (next, output) = step(value);
        match next {
            Some(next) => self.slots[index].state = SlotState::Occupied(next),
            None => {
                retire_or_free(&mut self.slots[index], index, &mut self.free);
                self.len -= 1;
            }
        }
        Some(output)
    }

    pub(crate) fn remove(&mut self, handle: u64) -> Option<T> {
        let index = self.matching_index(handle)?;
        let slot = &mut self.slots[index];
        if !matches!(slot.state, SlotState::Occupied(_)) {
            return None;
        }
        let prev = std::mem::replace(&mut slot.state, SlotState::Vacant);
        retire_or_free(slot, index, &mut self.free);
        self.len -= 1;
        prev.into_occupied()
    }

    pub(crate) fn retain(&mut self, mut keep: impl FnMut(u64, &mut T) -> bool) {
        for (index, slot) in self.slots.iter_mut().enumerate() {
            let handle = pack(index as u32, slot.generation);
            let keep_entry = match &mut slot.state {
                SlotState::Occupied(value) => keep(handle, value),
                SlotState::Vacant | SlotState::Reserved => continue,
            };
            if !keep_entry {
                retire_or_free(slot, index, &mut self.free);
                self.len -= 1;
            }
        }
    }

    pub(crate) fn clear(&mut self) {
        self.slots.clear();
        self.free.clear();
        self.len = 0;
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (u64, &T)> + '_ {
        self.slots.iter().enumerate().filter_map(|(index, slot)| {
            slot.state
                .occupied()
                .map(|value| (pack(index as u32, slot.generation), value))
        })
    }

    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = (u64, &mut T)> + '_ {
        self.slots
            .iter_mut()
            .enumerate()
            .filter_map(|(index, slot)| {
                let generation = slot.generation;
                slot.state
                    .occupied_mut()
                    .map(move |value| (pack(index as u32, generation), value))
            })
    }

    pub(crate) fn keys(&self) -> impl Iterator<Item = u64> + '_ {
        self.iter().map(|(handle, _)| handle)
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &T> + '_ {
        self.slots.iter().filter_map(|slot| slot.state.occupied())
    }

    pub(crate) fn values_mut(&mut self) -> impl Iterator<Item = &mut T> + '_ {
        self.slots
            .iter_mut()
            .filter_map(|slot| slot.state.occupied_mut())
    }

    pub(crate) fn into_values(self) -> impl Iterator<Item = T> {
        self.slots
            .into_iter()
            .filter_map(|slot| slot.state.into_occupied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VAL_A: u32 = 10;
    const VAL_B: u32 = 20;
    const VAL_B_DELTA: u32 = 5;
    const VAL_C: u32 = 30;
    const RETAINED_SLOT_COUNT: usize = 2;

    #[test]
    fn insert_get_get_mut_remove_and_iter() {
        let mut table = HandleTable::new();
        assert!(table.is_empty());
        let h_a = table.insert(VAL_A);
        let h_b = table.insert(VAL_B);
        assert!(!table.is_empty());
        assert_eq!(table.iter().count(), RETAINED_SLOT_COUNT);
        assert_eq!(table.get(h_a), Some(&VAL_A));
        if let Some(slot) = table.get_mut(h_b) {
            *slot += VAL_B_DELTA;
        }
        assert_eq!(
            table.iter().map(|(h, v)| (h, *v)).collect::<Vec<_>>(),
            vec![(h_a, VAL_A), (h_b, VAL_B + VAL_B_DELTA)]
        );
        assert_eq!(table.remove(h_a), Some(VAL_A));
        assert_eq!(table.iter().count(), 1);
        assert_eq!(table.get(h_a), None);
        assert_eq!(table.remove(h_a), None);
    }

    #[test]
    fn stale_and_garbage_handles_are_rejected_after_slot_reuse() {
        let mut table = HandleTable::new();
        let first = table.insert(VAL_A);
        assert_eq!((first as f64) as u64, first);
        assert_eq!(table.remove(first), Some(VAL_A));
        let reused = table.insert(VAL_C);
        assert_eq!((reused as f64) as u64, reused);
        assert_ne!(first, reused);
        assert_eq!(table.get(first), None);
        assert_eq!(table.remove(first), None);
        assert_eq!(table.get(reused), Some(&VAL_C));
        assert_eq!(table.get(0), None);
        assert_eq!(table.get(u64::MAX), None);
    }

    #[test]
    fn reserve_insert_reserved_and_cancel_reserved_preserve_invariants() {
        let mut table = HandleTable::new();
        let cancelled = table.reserve().expect("reserve");
        assert!(table.is_empty());
        assert_eq!(table.get(cancelled), None);
        table.cancel_reserved(cancelled);
        assert!(table.is_empty());

        let reserved = table.reserve().expect("re-reserve");
        assert_ne!(reserved, cancelled);
        assert_eq!(table.get(cancelled), None);
        table.insert_reserved(reserved, VAL_B);
        assert!(!table.is_empty());
        assert_eq!(table.iter().count(), 1);
        assert_eq!(table.get(reserved), Some(&VAL_B));
        assert_eq!(table.into_values().collect::<Vec<_>>(), vec![VAL_B]);
    }

    #[test]
    fn transition_and_retain_preserve_or_retire_handles() {
        let mut table = HandleTable::new();
        let kept = table.insert(VAL_A);
        let removed = table.insert(VAL_B);
        let retained = table.transition(kept, |value| (Some(value + VAL_B_DELTA), value));
        assert_eq!(retained, Some(VAL_A));
        assert_eq!(table.get(kept), Some(&(VAL_A + VAL_B_DELTA)));
        assert_eq!(
            table.transition(removed, |value| (None, value)),
            Some(VAL_B)
        );
        assert_eq!(table.get(removed), None);
        assert_eq!(
            table.transition(removed, |value| (Some(value), value)),
            None
        );
        for (_, value) in table.iter_mut() {
            *value += VAL_B_DELTA;
        }
        assert_eq!(table.get(kept), Some(&(VAL_A + 2 * VAL_B_DELTA)));
        table.retain(|handle, _| handle != kept);
        assert!(table.is_empty());
        assert_eq!(table.get(kept), None);
    }
}
