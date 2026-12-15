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

