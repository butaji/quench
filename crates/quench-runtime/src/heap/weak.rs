use super::root::WeakHandle;
use super::*;

/// The cell in slot `index`, if the slot holds one.
fn live_cell_mut(slots: &mut SlotArena, index: u32) -> Option<&mut Cell> {
    slots
        .get_mut(index as usize)
        .and_then(|slot| slot.cell.as_mut())
}

impl Heap {
    pub(crate) fn weak_reference_value(&self, reference: RootId) -> Option<Value> {
        match self.get(self.root_value(reference)?)? {
            Cell::WeakRef {
                target: Some(target),
                ..
            } => self.weak_value(*target),
            _ => None,
        }
    }

    #[quench_macros::test_visible]
    pub(crate) fn weak_handle(&self, value: Value) -> Option<WeakHandle> {
        value.heap_index()?;
        self.is_live(value).then_some(WeakHandle { value })
    }

    #[quench_macros::test_visible]
    pub(crate) fn weak_value(&self, handle: WeakHandle) -> Option<Value> {
        let live = self.is_live(handle.value);
        live.then_some(handle.value)
    }
}

#[derive(Clone, Copy)]
struct PendingWeakValue {
    value: Value,
    next: Option<usize>,
}

/// Collection-local conditional edges, indexed by their unmarked key identity.
#[derive(Default)]
pub(super) struct EphemeronWork {
    heads: FxHashMap<Value, usize>,
    values: Vec<PendingWeakValue>,
}

impl EphemeronWork {
    /// Whether some weak map value waits for `identity` to be marked: `newly_marked` has
    /// work for it beyond scanning a weak map's own entries.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn awaits_key(&self, identity: Value) -> bool {
        !self.heads.is_empty() && self.heads.contains_key(&identity)
    }

    // Inlined into each mark visit, as `Heap::array_children`: most calls find no weak map
    // and no pending key.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn newly_marked(
        &mut self,
        identity: Value,
        cell: Option<&Cell>,
        is_marked: impl FnMut(Value) -> bool,
        work: &mut Vec<Value>,
    ) {
        self.scan_owner(identity, cell, is_marked, work);
    }

    pub(super) fn remembered(
        &mut self,
        identity: Value,
        cell: &Cell,
        is_marked: impl FnMut(Value) -> bool,
        work: &mut Vec<Value>,
    ) {
        self.scan_owner(identity, Some(cell), is_marked, work);
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn scan_owner(
        &mut self,
        identity: Value,
        cell: Option<&Cell>,
        mut is_marked: impl FnMut(Value) -> bool,
        work: &mut Vec<Value>,
    ) {
        if !self.heads.is_empty() {
            let mut next = self.heads.remove(&identity);
            while let Some(index) = next {
                let pending = self.values[index];
                work.push(pending.value);
                next = pending.next;
            }
        }
        let Some(Cell::WeakMap { entries, .. }) = cell else {
            return;
        };
        for (key, value) in entries.iter() {
            if key.heap_index().is_none() || value.heap_index().is_none() || is_marked(*value) {
                continue;
            }
            if is_marked(*key) {
                work.push(*value);
            } else {
                let index = self.values.len();
                let next = self.heads.insert(*key, index);
                self.values.push(PendingWeakValue {
                    value: *value,
                    next,
                });
            }
        }
    }
}

impl Heap {
    /// Prunes the weak entries whose keys or targets the mark left unmarked: every live weak
    /// cell's after a full collection, the young and remembered ones' after a minor one. The
    /// young weak cells a minor collection under `age` keeps young (`PromotionAge::ages`)
    /// stay listed for the next one: marked, not yet aged.
    pub(super) fn prune_weak_entries(
        &mut self,
        full: bool,
        age: PromotionAge,
    ) -> Vec<(Value, Value)> {
        let Self {
            aged,
            slots,
            young_weak,
            weak_cells,
            remembered,
            ..
        } = self;
        let mark_bits = mark_bits!(self);
        let mut finalization_jobs = Vec::new();
        let is_marked = |value: Value| mark_bits.is_marked(value);
        if full {
            Self::prune_full_weak_cells(weak_cells, slots, &is_marked, &mut finalization_jobs);
        } else {
            for index in young_weak.iter().chain(remembered.iter()).copied() {
                if let Some(cell) = live_cell_mut(slots, index) {
                    Self::prune_weak_cell(cell, &is_marked, &mut finalization_jobs);
                }
            }
        }
        if full || !age.ages() {
            young_weak.clear();
        } else {
            young_weak.retain(|&index| {
                let (word, bit) = slot_bit(index as usize);
                is_marked(Value::heap(index)) && aged.get(word).is_none_or(|ages| ages & bit == 0)
            });
        }
        finalization_jobs
    }

    /// A full collection prunes the cells with weak entries it knows of: a marked index stays,
    /// once, while its cell still has weak entries; the sweep frees the rest. Indices a reused
    /// slot repeats are pruned once.
    fn prune_full_weak_cells(
        weak_cells: &mut Vec<u32>,
        slots: &mut SlotArena,
        is_marked: &impl Fn(Value) -> bool,
        finalization_jobs: &mut Vec<(Value, Value)>,
    ) {
        weak_cells.sort_unstable();
        weak_cells.dedup();
        weak_cells.retain(|&index| {
            if !is_marked(Value::heap(index)) {
                return false;
            }
            match live_cell_mut(slots, index) {
                Some(cell) if cell.has_weak_entries() => {
                    Self::prune_weak_cell(cell, is_marked, finalization_jobs);
                    true
                }
                _ => false,
            }
        });
    }

    fn prune_weak_cell(
        cell: &mut Cell,
        is_marked: &impl Fn(Value) -> bool,
        finalization_jobs: &mut Vec<(Value, Value)>,
    ) {
        match cell {
            Cell::WeakMap { entries, .. } => entries.retain(|(key, _)| is_marked(*key)),
            Cell::WeakSet { entries, .. } => entries.retain(|key| is_marked(*key)),
            Cell::WeakRef { target, .. } => {
                if !target.is_some_and(|target| is_marked(target.value)) {
                    *target = None;
                }
            }
            Cell::FinalizationRegistry {
                callback, entries, ..
            } => {
                entries.retain_mut(|entry| {
                    let live = is_marked(entry.target.value);
                    if entry.token.is_some_and(|token| !is_marked(token.value)) {
                        entry.token = None;
                    }
                    if !live {
                        finalization_jobs.push((*callback, entry.held));
                    }
                    live
                });
            }
            _ => {}
        }
    }
}
