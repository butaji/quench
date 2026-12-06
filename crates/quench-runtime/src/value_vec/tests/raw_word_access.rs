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

fn check_a_slot_word_decodes_to_the_value_it_encodes() {
    assert!(
        encode_slot(
            SlotType::Number,
            Value::number(f64::from_bits(0xfff8_dead_beef_0001))
        )
        .as_number()
        .is_some_and(f64::is_nan)
    );
}

/// Every value a slot word can hold, as a sample across the Number, integer, constant and
/// heap encodings.
fn slot_sample_values() -> impl Iterator<Item = Value> {
    let numbers = [
        0.0,
        -0.0,
        1.0,
        -1.0,
        0.5,
        2_147_483_647.0,
        2_147_483_648.0,
        -2_147_483_648.0,
        -2_147_483_649.0,
        1e300,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        f64::MIN_POSITIVE,
        4_503_599_627_370_496.0,
    ];
    let integers = [0, 1, -1, i32::MAX, i32::MIN, 1 << 30];
    numbers
        .map(Value::number)
        .into_iter()
        .chain(integers.map(Value::integer))
        .chain([
            Value::NULL,
            Value::UNDEFINED,
            Value::TRUE,
            Value::direct_object(3),
            Value::direct_string(3),
            Value::DELETED,
        ])
}

/// Every value a slot of owner type `ty` holds, per type: encoding then decoding returns the value.
#[test]
fn a_slot_word_decodes_to_the_value_it_encodes() {
    for ty in SlotType::ALL.iter().copied() {
        for value in slot_sample_values().filter(|value| {
            crate::typed_ir::Type::immediate(*value).is_subtype(ty.ty()) || ty == SlotType::Tagged
        }) {
            assert_eq!(
                decode_slot(ty, encode_slot(ty, value)),
                value,
                "{ty:?} {value:?}"
            );
        }
    }
    // A NaN carrying a payload is no word a Number slot holds: the canonical NaN is.
    check_a_slot_word_decodes_to_the_value_it_encodes();
}

/// A Number slot holds the IEEE double of its Number, an integer as the integral double.
#[test]
fn a_number_slot_holds_raw_doubles_that_keep_their_identity_when_read() {
    let word = encode_slot(SlotType::Number, Value::integer(7));
    assert_eq!(word.to_bits(), 7.0_f64.to_bits());
    assert_eq!(decode_slot(SlotType::Number, word), Value::integer(7));
    assert_ne!(Value::number(-0.0).to_bits(), Value::integer(0).to_bits());
    assert_eq!(
        decode_slot(
            SlotType::Number,
            encode_slot(SlotType::Number, Value::number(-0.0))
        )
        .to_bits(),
        (-0.0_f64).to_bits()
    );
    // 2^31 is no int32: it stays a double through the round trip, and an integral double that is
    // one comes back as the int32 every other Number slot holds, so `===` and index tests agree.
    assert_eq!(
        decode_slot(SlotType::Number, Value::number(2_147_483_648.0)).as_int(),
        None
    );
    assert_eq!(
        decode_slot(SlotType::Number, Value::number(3.0)).as_int(),
        Some(3)
    );
    assert_eq!(
        decode_slot(SlotType::Number, Value::from_bits(3.0_f64.to_bits())).as_int(),
        Some(3)
    );
}
