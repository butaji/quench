//! Value vector tests: raw word access.

use super::*;

#[test]
fn slot_observations_share_owners_and_widen_semantically() {
    let mut arena = ValueArena::default();
    assert!(!arena.note_slot_value(u32::MAX, usize::MAX, Value::NULL));
    arena.track();
    arena.register_derived_shape(1, 1, None);
    arena.register_derived_shape(2, 2, Some((1, 1)));
    assert_eq!(arena.slot_owner(1, 0), arena.slot_owner(2, 0));
    assert!(arena.note_slot_value(1, 0, Value::NULL));
    assert!(arena.note_slot_value(2, 0, Value::direct_object(7)));
    assert_eq!(arena.slot_observation(1, 0), SlotType::DirectObjectOrNull);
    assert!(!arena.note_slot_value(2, 0, Value::direct_object(8)));
    assert!(arena.note_slot_value(2, 1, Value::number(0.5)));
    assert_eq!(arena.slot_observation(2, 1), SlotType::Number);
    assert!(arena.note_slot_value(1, 0, Value::UNDEFINED));
    assert_eq!(
        arena.slot_observation(2, 0),
        SlotType::DirectObjectOrNullish
    );
    assert!(arena.note_slot_value(2, 0, Value::integer(1)));
    assert_eq!(arena.slot_observation(1, 0), SlotType::Tagged);
    assert_eq!(arena.slot_observation(2, 1), SlotType::Number);
    arena.track();
    assert_eq!(arena.slot_observation(2, 0), SlotType::None);
    assert_eq!(arena.slot_observation(2, 1), SlotType::None);
}
