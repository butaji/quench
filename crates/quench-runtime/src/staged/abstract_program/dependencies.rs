//! Exercise the actual solve subscriptions, including negative lookups.
use super::{Abstract, Location};
use crate::staged::abstract_keys::ANY_KEY;

fn subscribed() -> Abstract {
    let mut stage = Abstract::default();
    for (body, site, atom) in [(0, 0, 1), (1, 0, 2), (2, 1, 1)] {
        stage.readers.current = Some(body);
        stage.own(site, atom);
    }
    stage.readers.current = Some(3);
    stage.watch(Location::Object(0));
    stage
}

#[test]
fn growth_only_wakes_matching_and_whole_object_readers() {
    let mut stage = subscribed();
    stage.changed_field(0, 1);
    let pending = &stage.readers.pending;
    assert!(pending.contains(0) && pending.contains(3));
    assert!(!pending.contains(1) && !pending.contains(2));
    stage.readers.pending.clear();
    stage.changed_field(0, 2);
    assert!(stage.readers.pending.contains(1));
}

#[test]
fn unknown_keys_and_structural_changes_wake_all_readers_of_the_site() {
    for wildcard in [true, false] {
        let mut stage = subscribed();
        if wildcard {
            stage.changed_field(0, ANY_KEY);
        } else {
            stage.changed(Location::Object(0));
        }
        let pending = &stage.readers.pending;
        assert!(pending.contains(0) && pending.contains(1) && pending.contains(3));
        assert!(!pending.contains(2));
    }
}
