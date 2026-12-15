//! Value vector tests: raw word access.

use super::*;
use quench_edge::ShapeId;

#[test]
fn slot_observations_share_owners_and_widen_semantically() {
    let mut arena = ValueArena::default();
    assert!(!arena.note_slot_value(u32::MAX, usize::MAX, Value::NULL, Referent::Unseen));
    arena.track();
    arena.register_derived_shape(ShapeId::from_raw(1), 1, None);
    arena.register_derived_shape(ShapeId::from_raw(2), 2, Some((ShapeId::from_raw(1), 1)));
    assert_eq!(arena.slot_owner(1, 0), arena.slot_owner(2, 0));
    widen_shared_slots(&mut arena);
    retrack_after_widening(&mut arena);
}

/// Observations of the slots that share an owner widen them: an object link, then a number, then a tagged value.
fn widen_shared_slots(arena: &mut ValueArena) {
    assert!(arena.note_slot_value(1, 0, Value::NULL, Referent::Unseen));
    assert!(arena.note_slot_value(2, 0, Value::direct_object(7), Referent::Shape(ShapeId::from_raw(7))));
    assert_eq!(arena.slot_observation(1, 0).class(), SlotType::DirectObjectOrNull);
    assert!(!arena.note_slot_value(2, 0, Value::direct_object(7), Referent::Shape(ShapeId::from_raw(7))));
    assert!(arena.note_slot_value(2, 0, Value::direct_object(8), Referent::Shape(ShapeId::from_raw(8))));
    assert_eq!(arena.slot_observation(2, 0).class(), SlotType::DirectObjectOrNull);
    assert!(arena.note_slot_value(2, 1, Value::number(0.5), Referent::Unseen));
    assert_eq!(arena.slot_observation(2, 1).class(), SlotType::Number);
    assert!(arena.note_slot_value(1, 0, Value::UNDEFINED, Referent::Unseen));
    assert_eq!(
        arena.slot_observation(2, 0).class(),
        SlotType::DirectObjectOrNullish
    );
    assert!(arena.note_slot_value(2, 0, Value::integer(1), Referent::Unseen));
    assert_eq!(arena.slot_observation(1, 0).class(), SlotType::Tagged);
    assert_eq!(arena.slot_observation(2, 1).class(), SlotType::Number);
}

/// Re-tracking the arena after its observations widened clears them, and the next observations of a shared
/// owner's slot widen it again from the new admission.
fn retrack_after_widening(arena: &mut ValueArena) {
    arena.track();
    assert_eq!(arena.slot_observation(2, 0).class(), SlotType::None);
    assert_eq!(arena.slot_observation(2, 1).class(), SlotType::None);
    assert!(arena.note_slot_value(1, 0, Value::direct_object(3), Referent::Shape(ShapeId::from_raw(3))));
    assert_eq!(arena.slot_observation(1, 0).ty(), crate::typed_ir::Type::direct_object(ShapeId::from_raw(3)));
    assert!(arena.note_slot_value(2, 0, Value::direct_object(4), Referent::Mixed));
    assert_eq!(arena.slot_observation(1, 0).ty(), crate::typed_ir::Type::DIRECT_OBJECT_FAMILY);
}
