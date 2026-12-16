//! Write barriers. A store into `target` needs a barrier when `value` does not outlive
//! `target`: the longer-lived object would point at a shorter-lived value.

use crate::lifetime::escape::{Event, Solution};
use crate::lifetime::lattice::{Lifetime, Regions, outlives};

const WORD_BITS: usize = u64::BITS as usize;

pub fn needs_barrier(target: Lifetime, value: Lifetime, regions: &Regions) -> bool {
    target != Lifetime::Register && !outlives(value, target, regions)
}

/// One bit per event index; set only for `StoreField` events that need a barrier.
#[derive(Debug)]
pub struct BarrierFacts {
    bits: Vec<u64>,
}

impl BarrierFacts {
    pub fn build(events: &[Event], solution: &Solution, regions: &Regions) -> Self {
        let mut bits = vec![0u64; events.len().div_ceil(WORD_BITS)];
        for (index, event) in events.iter().enumerate() {
            if let Event::StoreField { object, value } = *event {
                let target = solution.value_lifetime(object);
                let stored = solution.value_lifetime(value);
                if needs_barrier(target, stored, regions) {
                    bits[index / WORD_BITS] |= 1u64 << (index % WORD_BITS);
                }
            }
        }
        BarrierFacts { bits }
    }

    pub fn needs(&self, event_index: usize) -> bool {
        self.bits[event_index / WORD_BITS] & (1u64 << (event_index % WORD_BITS)) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifetime::escape::{SiteId, ValueId, solve};

    fn store(object: u32, value: u32) -> Event {
        Event::StoreField { object: ValueId(object), value: ValueId(value) }
    }

    #[test]
    fn region_object_with_region_value_needs_no_barrier() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        assert!(!needs_barrier(Lifetime::Region(r), Lifetime::Region(r), &rg));
    }

    #[test]
    fn outliving_value_needs_no_barrier_for_static_or_heap_targets() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        assert!(!needs_barrier(Lifetime::Static, Lifetime::Heap, &rg));
        assert!(!needs_barrier(Lifetime::Heap, Lifetime::Heap, &rg));
        assert!(!needs_barrier(Lifetime::Static, Lifetime::Static, &rg));
        assert!(!needs_barrier(Lifetime::Region(r), Lifetime::Heap, &rg));
    }

    #[test]
    fn younger_value_needs_a_barrier() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let inner = rg.child(r);
        assert!(needs_barrier(Lifetime::Heap, Lifetime::Region(r), &rg));
        assert!(needs_barrier(Lifetime::Heap, Lifetime::Static, &rg));
        assert!(needs_barrier(Lifetime::Region(r), Lifetime::Region(inner), &rg));
    }

    #[test]
    fn register_target_never_needs_a_barrier() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        assert!(!needs_barrier(Lifetime::Register, Lifetime::Region(r), &rg));
    }

    #[test]
    fn solved_stores_never_need_a_barrier() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let events = [
            Event::Alloc { site: SiteId(0), value: ValueId(0), region: r },
            Event::Alloc { site: SiteId(1), value: ValueId(1), region: r },
            store(0, 1),
            Event::StoreGlobal { value: ValueId(0) },
        ];
        let solution = solve(&events, 2, 2, &rg);
        let facts = BarrierFacts::build(&events, &solution, &rg);
        assert!(!facts.needs(2));
    }

    #[test]
    fn facts_mark_only_younger_stores_across_word_boundaries() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let solution = Solution::from_lifetimes(vec![
            Lifetime::Heap,
            Lifetime::Region(r),
        ]);
        let mut events = vec![Event::StoreGlobal { value: ValueId(0) }; WORD_BITS + 2];
        events[0] = store(0, 1);
        events[WORD_BITS + 1] = store(0, 1);
        events[1] = store(1, 0);
        let facts = BarrierFacts::build(&events, &solution, &rg);
        assert!(facts.needs(0));
        assert!(facts.needs(WORD_BITS + 1));
        assert!(!facts.needs(1));
        assert!(!facts.needs(WORD_BITS));
    }
}
