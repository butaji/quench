use super::*;
use crate::typed_ir::TypeOfValue;
use quench_edge::{ShapeId, LayoutId};

fn check_compact_observations_join_by_semantics_not_discriminant_order() {
    assert_eq!(
        SlotType::DirectObject.join(SlotType::Null),
        SlotType::DirectObjectOrNull
    );
    assert_eq!(
        SlotType::DirectObjectOrNull.join(SlotType::Undefined),
        SlotType::DirectObjectOrNullish
    );
    assert_eq!(
        SlotType::Int32.join(SlotType::DirectObject),
        SlotType::Tagged
    );
    assert_eq!(SlotType::String.join(SlotType::String), SlotType::String);
    assert_eq!(SlotType::String.join(SlotType::Null), SlotType::Tagged);
    assert_eq!(SlotType::Boolean.join(SlotType::Number), SlotType::Tagged);
}

#[test]
fn compact_observations_join_by_semantics_not_discriminant_order() {
    for (index, &left) in SlotType::ALL.iter().enumerate() {
        assert_eq!(left as usize, index);
        assert_eq!(SlotType::from_type(left.ty()), left);
        for &right in SlotType::ALL {
            let joined = left.join(right);
            assert_eq!(joined, SlotType::from_type(left.ty().join(right.ty())));
            assert_eq!(joined, right.join(left));
            assert!(left.ty().is_subtype(joined.ty()) && right.ty().is_subtype(joined.ty()));
            for &third in SlotType::ALL {
                assert_eq!(joined.join(third), left.join(right.join(third)));
            }
        }
    }
    check_compact_observations_join_by_semantics_not_discriminant_order();
    for value in [
        Value::direct_array(1),
        Value::direct_function(1),
        Value::heap(1),
        Value::DELETED,
    ] {
        assert_eq!(SlotType::from(value), SlotType::Tagged);
    }
    assert_eq!(SlotType::from(Value::TRUE), SlotType::Boolean);
    assert_eq!(SlotType::from(Value::direct_string(1)), SlotType::String);
    assert_of_matches_immediate_type();
}

fn assert_of_matches_immediate_type() {
    for value in [
        Value::integer(3),
        Value::number(0.5),
        Value::NULL,
        Value::UNDEFINED,
        Value::TRUE,
        Value::FALSE,
        Value::direct_array(1),
        Value::direct_string(1),
        Value::heap(1),
        Value::DELETED,
    ] {
        assert_eq!(
            SlotType::from(value),
            SlotType::from_type(Type::immediate(value))
        );
    }
}

/// `admits` is `join(of(value)) == self` arm by arm (the store fast path skips the join on it):
/// every representation against a value of every class, `-0`, NaN and the non-immediate words.
#[test]
fn admits_is_the_join_of_the_values_class() {
    let values = [
        Value::integer(3),
        Value::integer(i32::MIN),
        Value::number(0.5),
        Value::number(-0.0),
        Value::number(f64::NAN),
        Value::number(f64::INFINITY),
        Value::NULL,
        Value::UNDEFINED,
        Value::TRUE,
        Value::FALSE,
        Value::direct_object(1),
        Value::direct_array(1),
        Value::direct_function(1),
        Value::direct_string(1),
        Value::heap(1),
        Value::DELETED,
    ];
    for &slot in SlotType::ALL {
        for value in values {
            assert_eq!(
                quench_edge::prove_slot_class(slot, value.to_bits()).is_some(),
                slot.join(SlotType::from(value)) == slot,
                "{slot:?} admits {value:?}"
            );
        }
    }
}

#[test]
fn slot_types_and_referents_are_bounded_lattices() {
    quench_rows::lattice::assert_laws(SlotType::ALL);
    let one = LayoutSet::one(LayoutId::from_raw(10));
    let both = one.join(LayoutSet::one(LayoutId::from_raw(11)));
    quench_rows::lattice::assert_laws(&[
        Referent::Unseen,
        Referent::Mixed,
        Referent::Shape(ShapeId::from_raw(1)),
        Referent::Shape(ShapeId::from_raw(2)),
        Referent::Layouts { layouts: one, shape: ShapeId::from_raw(1) },
        Referent::Layouts { layouts: LayoutSet::one(LayoutId::from_raw(11)), shape: ShapeId::from_raw(1) },
        Referent::Layouts { layouts: both, shape: ShapeId::from_raw(1) },
        Referent::Layouts { layouts: one, shape: ShapeId::from_raw(2) },
    ]);
}

#[test]
fn admission_demands_only_the_constrained_facts() {
    let any = SlotObservation::new(SlotType::Tagged, Referent::Mixed);
    assert!(any.admits(|| panic!("top needs no class"), || panic!("top needs no referent")));
    let shape = Referent::Shape(ShapeId::from_raw(1));
    let object = SlotObservation::new(SlotType::DirectObject, shape);
    assert!(!object.admits(|| SlotType::Number, || panic!("class already failed")));
    assert!(object.admits(|| SlotType::DirectObject, || shape));
    assert!(!object.admits(|| SlotType::DirectObject, || Referent::Mixed));
}
