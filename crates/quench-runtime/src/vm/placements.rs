//! Activation-owned object slots. The collector takes ownership before it can reuse a slot.
use crate::Value;
use crate::staged::lifetime::Placed;
use crate::vm::{ProgramId, Vm};

/// Absolute position so suspended or collected segments never need to edit live frames.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(test, derive(Default))]
pub(in crate::vm) struct RegionMark(usize);

#[derive(Default)]
pub(super) struct RegionRecords {
    base: usize,
    slots: Vec<u32>,
}

impl RegionRecords {
    fn mark(&self) -> RegionMark {
        RegionMark(self.base + self.slots.len())
    }

    /// Older marks now refer to the start of the new segment.
    pub(super) fn transfer_to_collector(&mut self) {
        self.base = self.mark().0;
        self.slots.clear();
    }

    /// A saved activation can outlive the caller that resumed it.
    pub(super) fn suspend(&mut self, mark: RegionMark) {
        self.slots.truncate(mark.0.saturating_sub(self.base));
    }

    fn retire(&mut self, mark: RegionMark) -> impl Iterator<Item = u32> + '_ {
        self.slots.drain(mark.0.saturating_sub(self.base)..).rev()
    }
}

impl Vm {
    /// The proof of the allocation at `pc` of `function` in `program`: the published columns' answer, `None` (the
    /// collector's arena) else. A generator or async body is always on the collector (`placeable`).
    pub fn site_placed(&self, program: ProgramId, function: u32, pc: u32) -> Option<&Placed> {
        match self.placements.get(&(program, function)) {
            Some(columns) if self.placeable(program, function) => columns.at(function, pc),
            _ => None,
        }
    }

    /// Whether `function`'s allocations may take a placement: a generator or async body is always on the collector,
    /// since its activation outlives the call that made it.
    fn placeable(&self, program: ProgramId, function: u32) -> bool {
        self.programs
            .residual(program)
            .and_then(|code| code.function_get(function as usize))
            .is_some_and(|code| !(code.kind.is_async() || code.kind.is_generator()))
    }

    /// Applies the proof `placed` gives to `value`, the object a site just allocated. `None` and `Placed::Heap` are the
    /// collector's arena, which records nothing. A `Static` object is pinned as a root. A `Region` object is recorded in
    /// the running activation's region. A `Register` object keeps its heap record here: the interpreter keeps no
    /// variables, so it is region-recorded like a region object. The borrowed proof is minted afresh and spent through
    /// the site's typed handle (`Proof::alloc`), so the table that holds it keeps it.
    pub fn place_allocated(&mut self, placed: Option<&Placed>, value: Value) -> Value {
        match placed {
            None | Some(Placed::Heap(_)) => {}
            Some(Placed::Static(proof)) => self.pin_static_allocation(proof.mint().alloc(value).word()),
            Some(Placed::Region(proof)) => self.record_region(proof.mint().alloc(value).word()),
            Some(Placed::Register(proof)) => self.record_region(proof.mint().alloc(value).word()),
        }
        value
    }

    /// Pins `value`, a static site's object, as a root: the action of a `Static` proof (`place_allocated`), also taken
    /// by a lane row whose form the static proof chose.
    pub fn pin_static_allocation(&mut self, value: Value) {
        self.heap.pin_static(value);
    }

    /// Records `value`, an object a `Region` or `Register` allocation made, as a region record of the running
    /// activation. A value that is not a direct object is not recorded: its site stays on the collector.
    pub fn record_region(&mut self, value: Value) {
        if let Some(index) = value.direct_object_index() {
            self.region_records.slots.push(index);
        }
    }

    pub(super) fn enter_region(&self) -> RegionMark {
        self.region_records.mark()
    }

    pub(super) fn leave_region(&mut self, mark: RegionMark) {
        for id in self.region_records.retire(mark) {
            self.heap.release_object_record(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_hands_old_slots_to_gc_and_rebases_active_frames() {
        let mut records = RegionRecords::default();
        let caller = records.mark();
        records.slots.push(1);
        let callee = records.mark();
        records.slots.push(2);
        records.transfer_to_collector();
        records.slots.push(3);
        let nested = records.mark();
        records.slots.push(4);
        assert!(records.retire(nested).eq([4]));
        assert!(records.retire(callee).eq([3]));
        records.slots.push(5);
        assert!(records.retire(caller).eq([5]));
    }

    #[test]
    fn caller_cannot_release_a_suspended_frames_slots() {
        let mut records = RegionRecords::default();
        let caller = records.mark();
        records.slots.push(1);
        let saved = records.mark();
        records.slots.push(2);
        records.suspend(saved);
        assert!(records.retire(caller).eq([1]));
    }
}
