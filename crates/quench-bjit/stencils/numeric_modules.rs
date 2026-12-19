//! Project the same Number cases into shard dependencies and static dispatch.
macro_rules! numeric_modules {
    ($emit:ident) => {
        $emit! {
            arith "arith" "numeric/arith.rs" {
                ADD..=DIV | EXACT_ADD..=EXACT_MUL | EXACT_DIV => arith::arith_row::<K, DOUBLE, SPEC>,
                ADD_NO_OVERFLOW | SUB_NO_OVERFLOW => arith::arith_row::<K, false, true>,
            }
            relation "relation" "numeric/relation.rs" {
                LT..=NE => relation::compare_row::<K, DOUBLE, SPEC>,
                BIT_TEST => relation::bit_test_row,
                NULLISH_EQ => relation::nullish_row::<false, true, false>,
                NULLISH_NE => relation::nullish_row::<false, true, true>,
                STRICT_NULL_EQ => relation::nullish_row::<true, true, false>,
                STRICT_NULL_NE => relation::nullish_row::<true, true, true>,
                STRICT_UNDEFINED_EQ => relation::nullish_row::<true, false, false>,
                STRICT_UNDEFINED_NE => relation::nullish_row::<true, false, true>,
                BOOL_TRUE => relation::boolean_row::<true>,
                BOOL_FALSE => relation::boolean_row::<false>,
            }
            bitwise "bitwise" "numeric/bitwise.rs" {
                AND..=USHR | EXACT_AND..=EXACT_SHR => bitwise::bitwise_row::<K, NUMBER_FALLBACK>,
            }
            guard "guard" "numeric/guard.rs" {
                GUARD => guard::guard_row,
                UNBOX => guard::unbox_row,
                UNBOX_INT => guard::unbox_int_row,
            }
            control "control" "numeric/control.rs" {
                JUMP | JUMP_POLL | JUMP_WATCH | POLL | POLL_COUNT => control::control_row::<K>,
            }
            math "math" "numeric/math.rs" {
                REM | FLOOR_REM => math::remainder_row::<K, SPEC>,
                MATH_FIRST..=MATH_LAST => math::math_row::<K>,
                MIN | MAX => math::extreme_row::<K>,
                IMUL => math::imul_row::<SPEC>,
                CLZ32 => math::leading_zeros_row,
                INT_CASE => math::int_case_row,
                NEG => math::neg_row,
                EXACT_NEG => math::exact_neg_row::<SPEC>,
                EXACT_SQRT | EXACT_FLOOR | EXACT_CEIL | EXACT_ABS => math::exact_math_row::<K, SPEC>,
                EXACT_MIN | EXACT_MAX => math::exact_extreme_row::<K, SPEC>,
            }
            transfer "transfer" "numeric/transfer.rs" {
                MOVE | COPY | SPILL => transfer::copy_row,
                TAG_INIT => transfer::tag_init,
            }
            window "window" "numeric/window.rs" {
                COUNTED_PREP => window::counted_prep_row,
                COUNTED_STEP => window::counted_row,
            }
            truth "truth" "numeric/truth.rs" {
                JUMP_TRUE | JUMP_FALSE | JUMP_TRUE_NF | JUMP_FALSE_NF | NOT | NOT_NF => truth::truth_row::<K>,
            }
        }
    };
}
