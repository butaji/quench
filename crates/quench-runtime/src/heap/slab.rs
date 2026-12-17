//! A slab of values named by `u32` ids, with a free list. A record holds its slot's id, with
//! `NO_PART` for none: the parts of a record that hold no address it may keep (`PromiseRare`,
//! `IteratorHelper`, `GeneratorRecord`, `Parts`). A boxed value (`Slab<Box<T>>`) keeps its address
//! while the slab grows. Slot 0 is never handed out, so `NO_PART` names no slot.

use super::side_arena::NO_PART;
use crate::snapshot::{Reader, SnapshotError, SnapshotResult, Writer};

pub(crate) struct Slab<T> {
    slots: Vec<Option<T>>,
    free: Vec<u32>,
}

impl<T> Default for Slab<T> {
    fn default() -> Self {
        Self {
            slots: vec![None],
            free: Vec::new(),
        }
    }
}

/// Minimum vector capacity retained without shrinking after trimming.
pub(in crate::heap) const TRIM_MIN_CAPACITY: usize = 64;
/// Excess capacity multiplier over target length before shrinking a backing vector.
const TRIM_SHRINK_FACTOR: usize = 2;

/// Shrinks `vec` toward `vec.len().max(min_capacity)` when capacity exceeds twice that target,
/// returning freed backing bytes.
pub(in crate::heap) fn shrink_excess_vec<T>(vec: &mut Vec<T>, min_capacity: usize) -> usize {
    let target = vec.len().max(min_capacity);
    let before = vec.capacity();
    if before > target.saturating_mul(TRIM_SHRINK_FACTOR) {
        vec.shrink_to(target);
    }
    before.saturating_sub(vec.capacity()) * size_of::<T>()
}

impl<T> Slab<T> {
    /// Stores `value` in a free slot, or a new one, and returns its id. `None` past the id range.
    pub(crate) fn insert(&mut self, value: T) -> Option<u32> {
        if let Some(index) = self.free.pop() {
            self.slots[index as usize] = Some(value);
            return Some(index);
        }
        let index = u32::try_from(self.slots.len()).ok()?;
        self.slots.push(Some(value));
        Some(index)
    }

    /// The value in slot `id`; `None` for `NO_PART` and for a freed slot.
    pub(crate) fn get(&self, id: u32) -> Option<&T> {
        self.slots.get(id as usize)?.as_ref().filter(|_| id != NO_PART)
    }

    /// The value in slot `id`, mutably; `None` as for `get`.
    pub(crate) fn get_mut(&mut self, id: u32) -> Option<&mut T> {
        if id == NO_PART {
            return None;
        }
        self.slots.get_mut(id as usize)?.as_mut()
    }

    /// Frees slot `id` and returns its value. `NO_PART` and a freed slot are no-ops.
    pub(crate) fn remove(&mut self, id: u32) -> Option<T> {
        if id == NO_PART {
            return None;
        }
        let value = self.slots.get_mut(id as usize)?.take()?;
        self.free.push(id);
        Some(value)
    }

    /// Pops trailing free slots down to slot 0 (`NO_PART`), prunes and sorts the free list so
    /// lowest indices are reused first, and shrinks excess backing capacity.
    pub(crate) fn trim(&mut self) -> usize {
        while self.slots.len() > 1 && self.slots.last().is_some_and(Option::is_none) {
            self.slots.pop();
        }
        let limit = self.slots.len() as u32;
        self.free.retain(|&id| id < limit);
        if self.free.len() > 1 {
            self.free.sort_unstable_by(|a, b| b.cmp(a));
        }
        shrink_excess_vec(&mut self.slots, TRIM_MIN_CAPACITY)
            + shrink_excess_vec(&mut self.free, TRIM_MIN_CAPACITY)
    }

    /// The slots, first to last, slot 0 included, for a snapshot.
    pub(crate) fn slots(&self) -> &[Option<T>] {
        &self.slots
    }

    /// The free slots, which a snapshot keeps so restored records reuse them in order.
    pub(crate) fn free(&self) -> &[u32] {
        &self.free
    }

    /// Rebuilds a slab from a snapshot's slots and free list. `None` where there is no slot 0,
    /// or a free id names no slot, slot 0, or a slot that holds a value.
    pub(crate) fn restore(slots: Vec<Option<T>>, free: Vec<u32>) -> Option<Self> {
        let count = u32::try_from(slots.len()).ok()?;
        if count == 0 || slots[0].is_some() {
            return None;
        }
        let fits = free.iter().all(|&index| {
            index != NO_PART && index < count && slots[index as usize].is_none()
        });
        fits.then_some(Self { slots, free })
    }
}

/// Writes a slab as a snapshot section: its slot count, each slot's presence flag and value in
/// slot order, then the free list.
pub(crate) fn write_slab<T>(
    writer: &mut Writer,
    slab: &Slab<T>,
    mut write_value: impl FnMut(&mut Writer, &T) -> SnapshotResult<()>,
) -> SnapshotResult<()> {
    writer.len(slab.slots().len());
    for slot in slab.slots() {
        writer.bool(slot.is_some());
        if let Some(value) = slot {
            write_value(writer, value)?;
        }
    }
    writer.u32s(slab.free());
    Ok(())
}

/// Slots a snapshot reader reserves up front, so a hostile count cannot demand a huge buffer.
const PREALLOCATED_SLOTS: usize = 1 << 16;

/// Reads the slab `write_slab` wrote, its values read by `read_value`.
pub(crate) fn read_slab<T>(
    reader: &mut Reader<'_>,
    mut read_value: impl FnMut(&mut Reader<'_>) -> SnapshotResult<T>,
    what: &'static str,
) -> SnapshotResult<Slab<T>> {
    let count = reader.len()?;
    let mut slots = Vec::with_capacity(count.min(PREALLOCATED_SLOTS));
    for _ in 0..count {
        slots.push(if reader.bool()? {
            Some(read_value(reader)?)
        } else {
            None
        });
    }
    let free = reader.u32s()?;
    Slab::restore(slots, free)
        .ok_or_else(|| SnapshotError(format!("snapshot {what} do not fit")))
}

/// Writes the slots after slot 0 as a presence flag and value each, with no free list: restore
/// rebuilds it from the empty slots (`read_compact`).
pub(crate) fn write_compact<T>(
    writer: &mut Writer,
    slab: &Slab<T>,
    mut write_value: impl FnMut(&mut Writer, &T) -> SnapshotResult<()>,
) -> SnapshotResult<()> {
    let slots = slab.slots().get(1..).unwrap_or_default();
    writer.len(slots.len());
    for slot in slots {
        writer.bool(slot.is_some());
        if let Some(value) = slot {
            write_value(writer, value)?;
        }
    }
    Ok(())
}

/// Reads the slab `write_compact` wrote: each slot back to its id, the empty ones free, last
/// first.
pub(crate) fn read_compact<T>(
    reader: &mut Reader<'_>,
    mut read_value: impl FnMut(&mut Reader<'_>) -> SnapshotResult<T>,
) -> SnapshotResult<Slab<T>> {
    let count = reader.len()?;
    let mut slots = vec![None];
    let mut free = Vec::new();
    for id in 1..=count {
        if reader.bool()? {
            slots.push(Some(read_value(reader)?));
        } else {
            slots.push(None);
            free.push(id as u32);
        }
    }
    Ok(Slab { slots, free })
}

#[test]
fn snapshot_reuses_freed_slots_and_leaves_the_next_field_intact() {
    let mut slab = Slab::default();
    let first = slab.insert(11u32).unwrap();
    let live = slab.insert(22).unwrap();
    let last = slab.insert(33).unwrap();
    slab.remove(first);
    slab.remove(last);
    let mut writer = Writer::new();
    write_slab(&mut writer, &slab, |writer, value| {
        writer.u32(*value);
        Ok(())
    })
    .unwrap();
    writer.u32(live);
    let bytes = writer.finish();
    let mut reader = Reader::new(&bytes, None).unwrap();
    let mut copy = read_slab(&mut reader, |r| r.u32(), "fixture").unwrap();
    assert_eq!(reader.u32().unwrap(), live);
    reader.finish().unwrap();
    assert_eq!(copy.get(live), Some(&22));
    assert_eq!(copy.insert(44), Some(last));
    assert_eq!(copy.insert(55), Some(first));
}
