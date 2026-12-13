//! Typed IR tests: integer ranges and checks.

use super::*;
use crate::dataflow::WIDENING_ROUNDS;

#[test]
fn int32_representation_needs_a_range_proof() {
    for value in [-0.0, f64::NAN, f64::INFINITY, 2147483648.0, 0.5] {
        assert!(!Representation::Int32.accepts(Type::immediate(Value::number(value))));
        assert!(Representation::Float64.accepts(Type::immediate(Value::number(value))));
    }
    assert!(Representation::Tagged.accepts(Type::INT32));
    assert!(!Representation::Float64.accepts(Type::ANY));
    assert!(!Representation::Int32.accepts(Type::NEVER));
}

#[test]
fn a_fixed_location_or_observed_site_does_not_prove_its_value() {
    for binding in [BindingTime::Location, BindingTime::Site] {
        assert!(!Fact::number(Representation::Float64, binding, Proof::Static).verify());
        assert!(!Fact::number(Representation::Float64, binding, Proof::Definition).verify());
        assert!(Fact::number(Representation::Float64, binding, Proof::EntryGuard).verify());
    }
}

#[test]
fn selecting_an_int32_projection_does_not_prove_an_int32_result() {
    let fact = Fact::number(
        Representation::Int32,
        BindingTime::Dynamic,
        Proof::Definition,
    );
    assert_eq!(fact.ty, Type::NUMBER);
    assert_eq!(fact.projection, Projection::CheckedDefinitions);
    assert!(!Representation::Int32.accepts(fact.ty));
    assert!(!Representation::Int32.can_receive(Representation::Float64));
    assert!(!Representation::Float64.can_receive(Representation::Tagged));
    assert!(Representation::Float64.can_receive(Representation::Int32));
}

#[test]
fn checked_projection_admission_requires_a_numeric_int32_destination() {
    let definition = Fact::number(
        Representation::Int32,
        BindingTime::Dynamic,
        Proof::Definition,
    );
    assert!(definition.verified().is_some());
    for representation in [Representation::Float64, Representation::Tagged] {
        assert!(
            Fact {
                representation,
                ..definition
            }
            .verified()
            .is_none()
        );
    }
    for ty in [
        Type::NEVER,
        Type::ANY,
        Type::language(ValueType::Boolean),
        Type::NUMBER.join(Type::language(ValueType::BigInt)),
    ] {
        assert!(Fact { ty, ..definition }.verified().is_none());
    }
    assert!(
        Fact {
            ty: Type::INT32,
            ..definition
        }
        .verified()
        .is_some()
    );
}

#[test]
fn checked_definitions_cannot_stand_in_for_static_or_entry_proofs() {
    let definition = Fact::number(
        Representation::Int32,
        BindingTime::Dynamic,
        Proof::Definition,
    );
    for (binding, proof) in [
        (BindingTime::Static, Proof::Static),
        (BindingTime::Location, Proof::EntryGuard),
        (BindingTime::Site, Proof::EntryGuard),
    ] {
        let fact = Fact {
            binding,
            proof,
            ..definition
        };
        assert!(fact.verified().is_none(), "{fact:?}");
    }
    assert!(definition.verified().is_some());
    assert!(
        Fact::number(
            Representation::Int32,
            BindingTime::Location,
            Proof::EntryGuard
        )
        .verified()
        .is_some()
    );
}

#[test]
fn admission_rejects_missing_types_and_unproved_machine_views() {
    let canonical = Fact::tagged(BindingTime::Location, Proof::CanonicalValue);
    for malformed in [
        Fact {
            ty: Type::NEVER,
            ..canonical
        },
        Fact {
            representation: Representation::Float64,
            ..canonical
        },
        Fact {
            ty: Type::NUMBER,
            ..canonical
        },
        Fact {
            proof: Proof::Static,
            ..canonical
        },
        Fact {
            binding: BindingTime::Static,
            ..canonical
        },
    ] {
        assert!(malformed.verified().is_none(), "{malformed:?}");
    }
}

#[test]
fn admission_keeps_a_union_type_and_rejects_its_unproved_machine_view() {
    let canonical = Fact::tagged(BindingTime::Location, Proof::CanonicalValue);
    let union = Type::NUMBER.join(Type::language(ValueType::BigInt));
    let fact = Fact {
        ty: union,
        binding: BindingTime::Dynamic,
        proof: Proof::Definition,
        ..canonical
    };
    assert_eq!(fact.verified().unwrap().ty, union);
    assert!(
        Fact {
            representation: Representation::Float64,
            ..fact
        }
        .verified()
        .is_none()
    );
    assert_eq!(canonical.verified().unwrap().ty, Type::ANY);
}

#[test]
fn integer_ranges_are_number_subtypes_and_int32_is_the_widest_machine_range() {
    let wide = Type::int(IntRange {
        min: 0,
        max: i64::from(u32::MAX),
    });
    assert_eq!(Type::INT32, Type::int(IntRange::FULL));
    assert!(Type::int(IntRange { min: 0, max: 255 }).is_subtype(Type::INT32));
    assert!(Type::INT32.is_subtype(Type::NUMBER) && wide.is_subtype(Type::NUMBER));
    assert!(!wide.is_subtype(Type::INT32) && !Type::NUMBER.is_subtype(Type::INT32));
    assert!(
        Type::int(IntRange::singleton(3)).is_int32()
            && !wide.is_int32()
            && !Type::NUMBER.is_int32()
    );
    assert_eq!(Type::int(IntRange::singleton(3)).machine(), Type::INT32);
    assert_eq!(wide.machine(), Type::NUMBER);
    assert_eq!(Type::ANY.machine(), Type::ANY);
    assert_eq!(
        SlotType::from_type(Type::int(IntRange { min: 0, max: 255 })),
        SlotType::Int32
    );
    assert_eq!(SlotType::from_type(wide), SlotType::Number);
    let hull =
        Type::int(IntRange { min: 0, max: 9 }).join(Type::int(IntRange { min: 100, max: 200 }));
    assert_eq!(hull, Type::int(IntRange { min: 0, max: 200 }));
    assert_eq!(hull.join(Type::NUMBER), Type::NUMBER);
    assert!(
        !hull
            .join(Type::language(ValueType::String))
            .is_subtype(Type::NUMBER)
    );
}

#[test]
fn widening_contains_the_join_and_every_chain_of_widenings_terminates() {
    let mut types = integer_types();
    types.extend([Type::NEVER, Type::NUMBER, Type::language(ValueType::String)]);
    for start in &types {
        for next in &types {
            assert!(
                start.join(*next).is_subtype(start.widen(*next)),
                "{start:?} widen {next:?}"
            );
            let mut settled = *start;
            let mut steps = 0;
            loop {
                let widened = settled.widen(*next);
                if widened == settled {
                    break;
                }
                settled = widened;
                steps += 1;
                assert!(
                    steps <= 3,
                    "a widening chain of {start:?} by {next:?} does not settle"
                );
            }
        }
    }
    let counter = (1..=i64::from(WIDENING_ROUNDS) * 4)
        .fold(Type::int(IntRange::singleton(0)), |known, step| {
            known.widen(Type::int(IntRange { min: 0, max: step }))
        });
    assert_eq!(counter, Type::int(IntRange::NON_NEGATIVE));
}

#[test]
fn a_64_bit_integer_view_holds_the_integers_a_number_holds_exactly() {
    let exact = Type::int(IntRange::EXACT);
    assert!(Representation::Int64.accepts(exact));
    assert!(Representation::Int64.accepts(Type::INT32));
    assert!(!Representation::Int64.accepts(Type::int(IntRange::WORD)));
    assert!(!Representation::Int64.accepts(Type::NUMBER));
    assert!(!Representation::Int64.accepts(Type::NEVER));
    assert!(
        Representation::Float64.accepts(Type::int(IntRange::WORD))
            && !Representation::Int32.accepts(exact)
    );
    assert!(
        Representation::Int64.can_receive(Representation::Int32)
            && !Representation::Int32.can_receive(Representation::Int64)
    );
    assert!(
        Representation::Float64.can_receive(Representation::Int64)
            && !Representation::Int64.can_receive(Representation::Float64)
    );
    let held = Fact {
        ty: exact,
        representation: Representation::Int64,
        binding: BindingTime::Dynamic,
        proof: Proof::Definition,
        projection: Projection::Exact,
    };
    assert!(held.verified().is_some());
    assert!(
        Fact {
            ty: Type::int(IntRange::WORD),
            ..held
        }
        .verified()
        .is_none()
    );
}
