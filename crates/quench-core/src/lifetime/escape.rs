//! Escape analysis over an abstract event list. Every value starts at `Register`; each rule
//! raises a lifetime to what the event requires, and the solver sweeps the events until no
//! lifetime moves. Lifetimes only rise in a finite lattice, so the sweep terminates.
//!
//! Choices: `Copy` aliases share one cell (union-find). Each object has one `contents` cell
//! that every value stored into or loaded from it shares, so a loaded value is never shorter
//! lived than what the object holds. The analysis is flow-insensitive: stores and loads of one
//! object are one class.

use crate::lifetime::lattice::{Lifetime, RegionId, Regions, join};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValueId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SiteId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Alloc { site: SiteId, value: ValueId, region: RegionId },
    Copy { from: ValueId, to: ValueId },
    StoreField { object: ValueId, value: ValueId },
    LoadField { object: ValueId, to: ValueId },
    StoreGlobal { value: ValueId },
    Return { value: ValueId, region: RegionId },
    Capture { closure: ValueId, value: ValueId },
    CallArg { value: ValueId, callee_escapes: bool },
}

impl ValueId {
    fn ix(self) -> usize {
        self.0 as usize
    }
}

impl SiteId {
    fn ix(self) -> usize {
        self.0 as usize
    }
}

/// Solved lifetimes, indexed through the alias roots.
#[derive(Debug)]
pub struct Solution {
    root: Vec<u32>,
    lifetimes: Vec<Lifetime>,
    sites: Vec<Lifetime>,
}

impl Solution {
    pub fn value_lifetime(&self, value: ValueId) -> Lifetime {
        self.lifetimes[self.root[value.ix()] as usize]
    }

    pub fn site_lifetime(&self, site: SiteId) -> Lifetime {
        self.sites[site.ix()]
    }

    /// A solution whose values are their own alias roots, for tests of consumers.
    #[cfg(test)]
    pub(crate) fn from_lifetimes(lifetimes: Vec<Lifetime>) -> Solution {
        let root = (0..lifetimes.len() as u32).collect();
        Solution { root, lifetimes, sites: Vec::new() }
    }
}

pub fn solve(events: &[Event], values: usize, sites: usize, regions: &Regions) -> Solution {
    let mut solver = Solver::new(events, values, regions);
    while solver.sweep(events) {}
    let site_lifetimes = solver.site_lifetimes(events, sites);
    Solution { root: solver.root, lifetimes: solver.life, sites: site_lifetimes }
}

/// Per alias class (indexed by root): the solved lifetime, the lifetime of the object's
/// contents, and the floor an allocation imposes on anything that holds a reference to it.
struct Solver<'a> {
    regions: &'a Regions,
    root: Vec<u32>,
    floor: Vec<Lifetime>,
    life: Vec<Lifetime>,
    contents: Vec<Lifetime>,
}

impl<'a> Solver<'a> {
    fn new(events: &[Event], values: usize, regions: &'a Regions) -> Self {
        let root = alias_roots(events, values);
        let mut floor = vec![Lifetime::Register; values];
        for event in events {
            if let Event::Alloc { value, region, .. } = *event {
                let cell = root[value.ix()] as usize;
                floor[cell] = join(floor[cell], Lifetime::Region(region), regions);
            }
        }
        Solver {
            regions,
            root,
            floor,
            life: vec![Lifetime::Register; values],
            contents: vec![Lifetime::Register; values],
        }
    }

    fn cell(&self, value: ValueId) -> usize {
        self.root[value.ix()] as usize
    }

    fn sweep(&mut self, events: &[Event]) -> bool {
        let mut changed = false;
        for &event in events {
            changed |= self.apply(event);
        }
        changed
    }

    fn apply(&mut self, event: Event) -> bool {
        match event {
            Event::Alloc { .. } | Event::Copy { .. } => false,
            Event::StoreField { object, value } => self.store(object, value),
            Event::LoadField { object, to } => self.load(object, to),
            Event::StoreGlobal { value } => self.raise_value(value, Lifetime::Heap),
            Event::Return { value, region } => {
                let by = self.lift(region);
                self.raise_value(value, by)
            }
            Event::Capture { closure, value } => self.capture(closure, value),
            Event::CallArg { value, callee_escapes } => {
                let by = if callee_escapes {
                    Lifetime::Heap
                } else {
                    self.floor[self.cell(value)]
                };
                self.raise_value(value, by)
            }
        }
    }

    /// An object that holds references lives at least as long as its allocation region.
    fn hold(&mut self, object: ValueId) -> bool {
        let cell = self.cell(object);
        let by = self.floor[cell];
        raise(&mut self.life[cell], by, self.floor[cell], self.regions)
    }

    fn store(&mut self, object: ValueId, value: ValueId) -> bool {
        let held = self.hold(object);
        let o = self.cell(object);
        let v = self.cell(value);
        let by_object = self.life[o];
        let lifted = raise(&mut self.life[v], by_object, self.floor[v], self.regions);
        let shared = raise(&mut self.contents[o], self.life[v], Lifetime::Register, self.regions);
        let spread = raise(&mut self.life[v], self.contents[o], self.floor[v], self.regions);
        held | lifted | shared | spread
    }

    fn load(&mut self, object: ValueId, to: ValueId) -> bool {
        let o = self.cell(object);
        let t = self.cell(to);
        let fetched = raise(&mut self.life[t], self.contents[o], self.floor[t], self.regions);
        let returned = raise(&mut self.contents[o], self.life[t], Lifetime::Register, self.regions);
        fetched | returned
    }

    /// The closure holds `value`, so `value` outlives the closure.
    fn capture(&mut self, closure: ValueId, value: ValueId) -> bool {
        let held = self.hold(closure);
        let by = self.life[self.cell(closure)];
        held | self.raise_value(value, by)
    }

    fn raise_value(&mut self, value: ValueId, by: Lifetime) -> bool {
        let cell = self.cell(value);
        raise(&mut self.life[cell], by, self.floor[cell], self.regions)
    }

    /// Returning from `region` leaves its arena: the value must live in the parent.
    fn lift(&self, region: RegionId) -> Lifetime {
        self.regions.parent(region).map_or(Lifetime::Heap, Lifetime::Region)
    }

    fn site_lifetimes(&self, events: &[Event], sites: usize) -> Vec<Lifetime> {
        let mut out = vec![Lifetime::Register; sites];
        for event in events {
            if let Event::Alloc { site, value, .. } = *event {
                let cell = self.cell(value);
                out[site.ix()] = join(out[site.ix()], self.life[cell], self.regions);
            }
        }
        out
    }
}

/// Raises `cell` to at least `by`. A value that leaves `Register` also covers its allocation
/// `floor`, so it is never freed before the arena it was allocated in. Reports whether it moved.
fn raise(cell: &mut Lifetime, by: Lifetime, floor: Lifetime, regions: &Regions) -> bool {
    let mut next = join(*cell, by, regions);
    if next != Lifetime::Register {
        next = join(next, floor, regions);
    }
    let moved = next != *cell;
    *cell = next;
    moved
}

/// Union-find over `Copy` events, flattened so every value maps straight to its root.
fn alias_roots(events: &[Event], values: usize) -> Vec<u32> {
    let mut link: Vec<u32> = (0..values as u32).collect();
    for event in events {
        if let Event::Copy { from, to } = *event {
            let a = find(&mut link, from.0);
            let b = find(&mut link, to.0);
            link[a as usize] = b;
        }
    }
    (0..values as u32).map(|v| find(&mut link, v)).collect()
}

/// Root of `v` with path halving.
fn find(link: &mut [u32], mut v: u32) -> u32 {
    while link[v as usize] != v {
        let grand = link[link[v as usize] as usize];
        link[v as usize] = grand;
        v = grand;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifetime::lattice::Lifetime::{Heap, Register, Static};

    fn v(i: u32) -> ValueId {
        ValueId(i)
    }

    fn at(value: u32, region: RegionId) -> Event {
        Event::Alloc { site: SiteId(value), value: v(value), region }
    }

    fn run(events: &[Event], values: usize, regions: &Regions) -> Solution {
        solve(events, values, values, regions)
    }

    #[test]
    fn allocation_without_uses_stays_register() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let s = run(&[at(0, r)], 1, &rg);
        assert_eq!(s.value_lifetime(v(0)), Register);
    }

    #[test]
    fn store_field_lifts_object_and_value_to_allocation_region() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let ev = [at(0, r), at(1, r), Event::StoreField { object: v(0), value: v(1) }];
        let s = run(&ev, 2, &rg);
        assert_eq!(s.value_lifetime(v(0)), Lifetime::Region(r));
        assert_eq!(s.value_lifetime(v(1)), Lifetime::Region(r));
    }

    #[test]
    fn stored_value_outlives_a_nested_object_by_lifting_to_outer() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let inner = rg.child(r);
        let ev = [at(0, r), at(1, inner), Event::StoreField { object: v(0), value: v(1) }];
        let s = run(&ev, 2, &rg);
        assert_eq!(s.value_lifetime(v(1)), Lifetime::Region(r));
    }

    #[test]
    fn store_global_is_heap() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let s = run(&[at(0, r), Event::StoreGlobal { value: v(0) }], 1, &rg);
        assert_eq!(s.value_lifetime(v(0)), Heap);
    }

    #[test]
    fn storing_into_global_object_lifts_value_to_heap() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let ev = [
            at(0, r),
            at(1, r),
            Event::StoreField { object: v(0), value: v(1) },
            Event::StoreGlobal { value: v(0) },
        ];
        let s = run(&ev, 2, &rg);
        assert_eq!(s.value_lifetime(v(0)), Heap);
        assert_eq!(s.value_lifetime(v(1)), Heap);
    }

    #[test]
    fn return_lifts_to_parent_region() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let c = rg.child(r);
        let s = run(&[at(0, c), Event::Return { value: v(0), region: c }], 1, &rg);
        assert_eq!(s.value_lifetime(v(0)), Lifetime::Region(r));
    }

    #[test]
    fn return_from_root_region_is_heap() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let s = run(&[at(0, r), Event::Return { value: v(0), region: r }], 1, &rg);
        assert_eq!(s.value_lifetime(v(0)), Heap);
    }

    #[test]
    fn return_lifts_one_level_per_region_exit() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let c = rg.child(r);
        let g = rg.child(c);
        let s = run(&[at(0, g), Event::Return { value: v(0), region: g }], 1, &rg);
        assert_eq!(s.value_lifetime(v(0)), Lifetime::Region(c));
    }

    #[test]
    fn copies_share_one_lifetime() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let ev = [
            at(0, r),
            Event::Copy { from: v(0), to: v(1) },
            Event::Copy { from: v(1), to: v(2) },
            Event::StoreGlobal { value: v(2) },
        ];
        let s = run(&ev, 3, &rg);
        assert_eq!(s.value_lifetime(v(0)), Heap);
        assert_eq!(s.value_lifetime(v(1)), Heap);
    }

    #[test]
    fn loaded_value_shares_the_contents_of_its_object() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let ev = [
            at(0, r),
            at(1, r),
            Event::StoreField { object: v(0), value: v(1) },
            Event::LoadField { object: v(0), to: v(2) },
            Event::StoreGlobal { value: v(2) },
        ];
        let s = run(&ev, 3, &rg);
        assert_eq!(s.value_lifetime(v(1)), Heap);
        assert_eq!(s.value_lifetime(v(2)), Heap);
    }

    #[test]
    fn loading_from_a_never_stored_object_stays_register() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let ev = [at(0, r), Event::LoadField { object: v(0), to: v(1) }];
        let s = run(&ev, 2, &rg);
        assert_eq!(s.value_lifetime(v(1)), Register);
    }

    #[test]
    fn capture_makes_value_outlive_closure() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let c = rg.child(r);
        let ev = [at(0, r), at(1, c), Event::Capture { closure: v(0), value: v(1) }];
        let s = run(&ev, 2, &rg);
        assert_eq!(s.value_lifetime(v(0)), Lifetime::Region(r));
        assert_eq!(s.value_lifetime(v(1)), Lifetime::Region(r));
    }

    #[test]
    fn capture_by_global_closure_is_heap() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let ev = [
            at(0, r),
            Event::StoreGlobal { value: v(0) },
            at(1, r),
            Event::Capture { closure: v(0), value: v(1) },
        ];
        let s = run(&ev, 2, &rg);
        assert_eq!(s.value_lifetime(v(1)), Heap);
    }

    #[test]
    fn call_arg_that_escapes_is_heap() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let ev = [at(0, r), Event::CallArg { value: v(0), callee_escapes: true }];
        let s = run(&ev, 1, &rg);
        assert_eq!(s.value_lifetime(v(0)), Heap);
    }

    #[test]
    fn call_arg_that_does_not_escape_pins_to_allocation_region() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let ev = [at(0, r), Event::CallArg { value: v(0), callee_escapes: false }];
        let s = run(&ev, 1, &rg);
        assert_eq!(s.value_lifetime(v(0)), Lifetime::Region(r));
    }

    #[test]
    fn call_arg_of_unallocated_value_stays_register() {
        let rg = Regions::default();
        let ev = [Event::CallArg { value: v(0), callee_escapes: false }];
        let s = run(&ev, 1, &rg);
        assert_eq!(s.value_lifetime(v(0)), Register);
    }

    #[test]
    fn store_between_sibling_regions_joins_to_their_parent() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let c1 = rg.child(r);
        let c2 = rg.child(r);
        let ev = [at(0, c1), at(1, c2), Event::StoreField { object: v(0), value: v(1) }];
        let s = run(&ev, 2, &rg);
        assert_eq!(s.value_lifetime(v(0)), Lifetime::Region(c1));
        assert_eq!(s.value_lifetime(v(1)), Lifetime::Region(r));
    }

    #[test]
    fn store_between_unrelated_roots_is_static() {
        let mut rg = Regions::default();
        let r1 = rg.new_root();
        let r2 = rg.new_root();
        let ev = [at(0, r1), at(1, r2), Event::StoreField { object: v(0), value: v(1) }];
        let s = run(&ev, 2, &rg);
        assert_eq!(s.value_lifetime(v(1)), Static);
    }

    #[test]
    fn lifting_reaches_a_fixpoint_whatever_the_event_order() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let ev = [
            at(0, r),
            at(1, r),
            at(2, r),
            Event::StoreField { object: v(1), value: v(0) },
            Event::StoreField { object: v(2), value: v(1) },
            Event::StoreGlobal { value: v(2) },
        ];
        let s = run(&ev, 3, &rg);
        assert_eq!(s.value_lifetime(v(0)), Heap);
        assert_eq!(s.value_lifetime(v(1)), Heap);
    }

    #[test]
    fn site_lifetime_joins_values_allocated_at_the_site() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        let ev = [
            Event::Alloc { site: SiteId(0), value: v(0), region: r },
            Event::Alloc { site: SiteId(0), value: v(1), region: r },
            Event::Alloc { site: SiteId(1), value: v(2), region: r },
            Event::StoreGlobal { value: v(1) },
        ];
        let s = solve(&ev, 3, 3, &rg);
        assert_eq!(s.site_lifetime(SiteId(0)), Heap);
        assert_eq!(s.site_lifetime(SiteId(1)), Register);
        assert_eq!(s.site_lifetime(SiteId(2)), Register);
    }

    #[test]
    fn join_with_static_absorbs_region_values() {
        let mut rg = Regions::default();
        let r = rg.new_root();
        assert_eq!(join(Static, Lifetime::Region(r), &rg), Static);
    }
}
