//! The Lua truth rule reads a whole word. An index of zero does not prove
//! absence, and bits between the tag and the low word can identify a family.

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
