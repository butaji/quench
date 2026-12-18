use super::*;

/// One value of each kind the representations hold, the NaN as the runtime makes it.
fn samples() -> [Value; 7] {
    [
        Value::UNDEFINED,
        Value::NULL,
        Value::TRUE,
        Value::integer(5),
        Value::integer(-1),
        Value::number(0.5),
        Value::number(f64::NAN),
    ]
}

/// The samples a representation holds, in sample order, given its encoder.
fn held(encode: impl Fn(u64) -> Option<u64>) -> Vec<Value> {
    samples().into_iter().filter(|value| encode(value.to_bits()).is_some()).collect()
}

#[test]
fn shared_representations_have_identical_words_at_both_depths() {
    for closed in [ClosedRep::Int32, ClosedRep::Float64] {
        let open = closed.open().expect("shared representation");
        for value in samples().into_iter().chain([
            Value::integer(i32::MIN),
            Value::integer(i32::MAX),
            Value::number(-0.0),
            Value::number(f64::INFINITY),
        ]) {
            let bits = value.to_bits();
            assert_eq!(closed.encode(bits), open.encode(bits));
            if let Some(word) = open.encode(bits) {
                assert_eq!(closed.decode(word), Some(bits));
                assert_eq!(open.decode(word), Some(bits));
            }
        }
    }
}

#[test]
fn every_held_sample_round_trips() {
    for rep in [Rep::Int32, Rep::Int64, Rep::Float64, Rep::Tagged] {
        for value in held(|bits| rep.encode(bits)) {
            let word = rep.encode(value.to_bits()).unwrap();
            assert_eq!(rep.decode(word), Some(value.to_bits()), "{rep:?} {value:?}");
        }
    }
    let closed = [
        ClosedRep::Int32,
        ClosedRep::Float64,
        ClosedRep::Optional,
        ClosedRep::MaybeNumber,
        ClosedRep::Word,
        ClosedRep::Byte,
        ClosedRep::MaybeByte,
    ];
    for rep in closed {
        for value in held(|bits| rep.encode(bits)) {
            let word = rep.encode(value.to_bits()).unwrap();
            assert_eq!(rep.decode(word), Some(value.to_bits()), "{rep:?} {value:?}");
        }
    }
}

#[test]
fn each_representation_holds_exactly_its_values() {
    assert_eq!(held(|bits| Rep::Int32.encode(bits)), [Value::integer(5), Value::integer(-1)]);
    assert_eq!(held(|bits| Rep::Int64.encode(bits)), [Value::integer(5), Value::integer(-1)]);
    assert_eq!(held(|bits| Rep::Tagged.encode(bits)), samples());
    let numbers = [Value::integer(5), Value::integer(-1), Value::number(0.5), Value::number(f64::NAN)];
    assert_eq!(held(|bits| Rep::Float64.encode(bits)), numbers);
    let optional = [Value::UNDEFINED, Value::NULL, Value::integer(5), Value::integer(-1)];
    assert_eq!(held(|bits| ClosedRep::Optional.encode(bits)), optional);
    let absent = [Value::UNDEFINED, Value::NULL];
    assert_eq!(held(|bits| ClosedRep::MaybeNumber.encode(bits)), [absent.as_slice(), numbers.as_slice()].concat());
    assert_eq!(held(|bits| ClosedRep::Word.encode(bits)), [Value::UNDEFINED, Value::NULL]);
    assert_eq!(held(|bits| ClosedRep::Byte.encode(bits)), [Value::TRUE]);
    assert_eq!(held(|bits| ClosedRep::MaybeByte.encode(bits)), [Value::UNDEFINED, Value::NULL, Value::TRUE]);
    assert!(held(|bits| ClosedRep::Static.encode(bits)).is_empty());
}

#[test]
fn absent_words_are_the_layouts_constants() {
    let word = |rep: ClosedRep, value: Value| rep.encode(value.to_bits());
    assert_eq!(word(ClosedRep::Optional, Value::UNDEFINED), Some(ValueLayout::ABSENT_INT32 as u64));
    assert_eq!(word(ClosedRep::Optional, Value::NULL), Some(ValueLayout::NULL_INT32 as u64));
    assert_eq!(word(ClosedRep::MaybeNumber, Value::UNDEFINED), Some(ValueLayout::UNDEFINED_NUMBER));
    assert_eq!(word(ClosedRep::MaybeNumber, Value::NULL), Some(ValueLayout::NULL_NUMBER));
    assert_eq!(word(ClosedRep::Word, Value::NULL), Some(ValueLayout::NULL_WORD as u64));
    assert_eq!(word(ClosedRep::Word, Value::UNDEFINED), Some(ValueLayout::UNDEFINED_WORD as u64));
}

#[test]
fn encode_is_none_where_a_representation_cannot_hold_the_value() {
    assert_eq!(Rep::Int32.encode(Value::number(0.5).to_bits()), None);
    assert_eq!(Rep::Int32.encode(Value::number(f64::NAN).to_bits()), None);
    assert_eq!(ClosedRep::Optional.encode(Value::number(0.5).to_bits()), None);
    assert_eq!(ClosedRep::Float64.encode(Value::UNDEFINED.to_bits()), None);
    assert_eq!(ClosedRep::Float64.encode(Value::TRUE.to_bits()), None);
    assert_eq!(ClosedRep::Word.encode(Value::TRUE.to_bits()), None);
    assert_eq!(ClosedRep::Byte.encode(Value::integer(5).to_bits()), None);
    assert_eq!(ClosedRep::Static.encode(Value::integer(5).to_bits()), None);
}

#[test]
fn maybe_byte_keeps_booleans_apart_from_absent_words() {
    assert_eq!(ClosedRep::MaybeByte.encode(Value::TRUE.to_bits()), Some(ClosedRep::true_word()));
    assert_eq!(ClosedRep::MaybeByte.encode(Value::FALSE.to_bits()), Some(Value::FALSE.to_bits()));
    assert_eq!(ClosedRep::MaybeByte.encode(Value::UNDEFINED.to_bits()), Some(ValueLayout::UNDEFINED_WORD as u64));
    assert_eq!(ClosedRep::MaybeByte.encode(Value::NULL.to_bits()), Some(ValueLayout::NULL_WORD as u64));
    assert_eq!(ClosedRep::MaybeByte.decode(ValueLayout::UNDEFINED_WORD as u64), Some(Value::UNDEFINED.to_bits()));
    assert_eq!(ClosedRep::MaybeByte.decode(ClosedRep::true_word()), Some(Value::TRUE.to_bits()));
    assert_eq!(ClosedRep::MaybeByte.encode(Value::integer(5).to_bits()), None);
    // A byte of 0 or 1 ORed into the false word is its boolean word.
    assert_eq!(ClosedRep::false_word() | 1, ClosedRep::true_word());
}

#[test]
fn false_is_a_zero_byte_and_other_words_name_no_value() {
    assert_eq!(ClosedRep::Byte.encode(Value::FALSE.to_bits()), Some(0));
    assert_eq!(ClosedRep::Byte.decode(0), Some(Value::FALSE.to_bits()));
    assert_eq!(ClosedRep::Byte.decode(2), None);
    assert_eq!(Rep::Int32.decode(1 << 40), None);
    assert_eq!(ClosedRep::Word.decode(0x1000), None);
}
