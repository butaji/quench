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

/// Two dense arrays of three elements, one per base, each read once by its own reader.
fn dense_arrays(stage: &mut Abstract) -> [crate::staged::abstract_frame::Slot; 2] {
    use crate::staged::Allocation;
    use crate::staged::abstract_frame::Slot;
    use crate::staged::abstract_objects::Position;
    use crate::staged::abstract_word::AbstractWord;
    use crate::typed_ir::{IntRange, Type};
    use crate::ValueType;

    let key = |min, max| Slot::of_ints(IntRange { min, max });
    [false, true].map(|one_based| {
        let origin = i64::from(one_based);
        let site = stage.site_at(
            Position::Allocation(0, one_based as u32),
            Allocation::Array { length: 3, numbers: false, one_based },
        );
        let array = Slot {
            value: stage.record_of(site, AbstractWord::TOP),
            ty: Type::language(ValueType::Object),
        };
        stage.made_dense(array, 3);
        assert!(stage.within_elements(array, key(origin, origin + 2)));
        assert!(!stage.within_elements(array, key(origin - 1, origin)));
        assert!(!stage.within_elements(array, key(origin + 2, origin + 3)));
        stage.readers.current = Some(one_based as usize);
        stage.element_at(array, key(1, 2));
        array
    })
}

#[test]
fn a_hole_retires_only_readers_of_the_affected_sequence() {
    use crate::staged::abstract_frame::Slot;
    use crate::typed_ir::IntRange;

    let mut stage = Abstract::default();
    let arrays = dense_arrays(&mut stage);
    let key = |min, max| Slot::of_ints(IntRange { min, max });
    stage.readers.current = Some(3);
    assert!(stage.within_elements(arrays[1], key(1, 3)));
    stage.readers.current = Some(2);
    stage.holed(arrays[1]);
    assert!(stage.readers.pending.contains(3));
    assert!(!stage.within_elements(arrays[1], key(1, 2)));
    assert!(stage.readers.pending.contains(1));
    assert!(!stage.readers.pending.contains(0));
}

#[test]
fn joining_a_word_with_itself_preserves_its_exact_facts() {
    use crate::staged::abstract_frame::Slot;
    use crate::typed_ir::IntRange;

    let mut stage = Abstract::default();
    for int in [i32::MIN, -1, 0, 1, i32::MAX] {
        let slot = Slot::of_ints(IntRange::singleton(int));
        assert_eq!(stage.join(slot.value, slot.value), slot.value);
        assert_eq!(slot.join(&mut stage, slot), slot);
    }
}

#[test]
fn independent_edges_share_spare_versions_but_recursion_stays_bounded() {
    use super::{Argument, MAX_VARIANTS};
    let sources = [0; MAX_VARIANTS + 1];
    let edge = |caller, pc| Argument::Private { caller, pc };
    let mut versions = Vec::new();
    for caller in 0..MAX_VARIANTS as u32 {
        let key = edge(caller, 0);
        assert!(key.fits(&versions, &sources));
        versions.push((key, caller));
    }
    assert!(!edge(MAX_VARIANTS as u32, 0).fits(&versions, &sources));
    while versions.len() < MAX_VARIANTS * MAX_VARIANTS {
        let pc = versions.len() as u32;
        let key = edge(0, pc);
        assert!(key.fits(&versions, &sources));
        versions.push((key, pc));
    }
    assert!(!edge(0, u32::MAX).fits(&versions, &sources));
}
