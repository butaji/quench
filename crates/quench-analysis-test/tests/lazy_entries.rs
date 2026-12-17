//! Dependency handles are owned by the first write, and released on invalidation.
use quench_runtime::vm::lazy_table::LazyEntries;
use std::rc::Rc;

#[test]
fn cold_reads_and_retirement_do_not_allocate() {
    let mut entries = LazyEntries::<Option<Rc<usize>>, 64>::default();
    assert!(entries[63].is_none());
    assert!(entries.filled().is_none());
    entries.clear();
    assert!(entries.filled_mut().is_none());
}

#[test]
fn replacing_and_clearing_slots_releases_exactly_their_owners() {
    let mut entries = LazyEntries::<Option<Rc<usize>>, 16>::default();
    let owner = Rc::new(1);
    entries[3] = Some(owner.clone());
    entries[7] = Some(owner.clone());
    assert_eq!(entries.filled().unwrap().iter().flatten().count(), 2);
    entries[3] = None;
    assert_eq!(Rc::strong_count(&owner), 2);
    entries.clear();
    assert_eq!(Rc::strong_count(&owner), 1);
    assert!(entries.filled().is_none());
    entries[3] = Some(Rc::new(2));
    assert_eq!(entries[3].as_deref(), Some(&2));
    assert!(entries[7].is_none());
}
