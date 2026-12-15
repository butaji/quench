//! Activation-owned object slots. The collector takes ownership before it can reuse a slot.
use crate::Value;
use crate::staged::lifetime::Placement;
use crate::vm::Vm;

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
    pub fn place_allocated(&mut self, placement: Placement, value: Value) -> Value {
        match placement {
            Placement::Collector => {}
            Placement::StaticData => self.heap.pin_static(value),
            Placement::ActivationFrame => {
                if let Some(index) = value.direct_object_index() {
                    self.region_records.slots.push(index);
                }
            }
        }
        value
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
