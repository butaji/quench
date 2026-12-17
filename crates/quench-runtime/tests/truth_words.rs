//! The two truth rules share immediate tests. Only coercive truth interprets
//! floating-point bits, and a zero index alone never proves absence.

use quench_runtime::Value;
use quench_runtime::staged::{Concrete, value::nullish_or_false_truthy};
use quench_runtime::value::ValueLayout;

#[test]
fn nullish_or_false_matches_exact_words_across_tags_and_payloads() {
    let falsy = [Value::UNDEFINED, Value::NULL, Value::FALSE, Value::DELETED].map(Value::to_bits);
    let mut stage = Concrete::new();
    let mut check = |word| {
        assert_eq!(
            nullish_or_false_truthy(&mut stage, word),
            !falsy.contains(&word),
            "word {word:#018x}"
        );
    };

    for tag in 0..=u64::MAX >> ValueLayout::TAG_SHIFT {
        check(tag << ValueLayout::TAG_SHIFT);
    }
    for word in falsy {
        for bit in 0..ValueLayout::TAG_SHIFT {
            check(word | (1 << bit));
        }
    }
}

#[test]
fn only_coercive_truth_interprets_number_bits() {
    use quench_runtime::staged::value::tagged_truthiness;

    let mut stage = Concrete::new();
    for number in [
        0.0,
        -0.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::from_bits(1),
        1.5,
        -1.0,
        f64::from(i32::MAX) + 1.0,
    ] {
        // Exercise both the raw double and the canonical boxed form (+0 becomes int32).
        for bits in [number.to_bits(), Value::number(number).to_bits()] {
            assert_eq!(
                tagged_truthiness(&mut stage, bits),
                (false, number != 0.0 && !number.is_nan()),
                "word {bits:#018x}"
            );
            assert!(nullish_or_false_truthy(&mut stage, bits));
        }
    }
    for (value, truthy) in [
        (Value::NULL, false),
        (Value::UNDEFINED, false),
        (Value::FALSE, false),
        (Value::TRUE, true),
        (Value::direct_object(0), true),
    ] {
        let bits = value.to_bits();
        assert_eq!(tagged_truthiness(&mut stage, bits), (false, truthy));
        assert_eq!(nullish_or_false_truthy(&mut stage, bits), truthy);
    }
}
