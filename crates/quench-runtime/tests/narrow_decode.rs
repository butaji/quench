//! Compare staged slot decoding with the canonical upper words, including the
//! boundary between heap families and constants and the signed integer arm.

use quench_runtime::staged::{Concrete, object::decode_narrow_through};
use quench_runtime::value::{NARROW_UPPER_WORDS, NarrowLayout, Value, narrow_upper_words};

#[test]
fn narrow_codes_preserve_family_and_payload_at_both_index_limits() {
    let mut stage = Concrete::new();
    let table = narrow_upper_words() as u64;
    let max = (1_u32 << NarrowLayout::INDEX_BITS) - 1;
    for index in [0, 1, max - 1, max] {
        for code in 0..=NarrowLayout::CODE_MASK {
            let word = (index << NarrowLayout::INDEX_SHIFT) | (code << NarrowLayout::CODE_SHIFT);
            assert_eq!(
                decode_narrow_through(&mut stage, u64::from(word), table),
                NARROW_UPPER_WORDS[code as usize] | u64::from(index),
                "code {code}, index {index}"
            );
        }
    }
    let limit = 1_i32 << (NarrowLayout::INTEGER_BITS - 1);
    for value in [-limit, -1, 0, 1, limit - 1] {
        let word = ((value as u32) << NarrowLayout::CODE_SHIFT) | NarrowLayout::INTEGER_FLAG;
        assert_eq!(
            decode_narrow_through(&mut stage, u64::from(word), table),
            Value::integer(value).to_bits(),
            "integer {value}"
        );
    }
}
