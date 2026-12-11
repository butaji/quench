use super::*;

/// The JS meanings the tiers must take from their staged home. Each group is a spelling that only a
/// hand-written implementation has: a call to the home (`math::int_multiply(...)`) matches none.
pub(super) const FINGERPRINTS: &[Fingerprint] = &[
    Fingerprint {
        name: "to_uint32",
        home: &["quench-runtime/src/staged/math.rs"],
        groups: &[
            &["% 4294967296"],
            &["% 4_294_967_296"],
            &["rem_euclid(4294967296"],
            &["rem_euclid(4_294_967_296"],
            &["0x1_0000_0000"],
            &["powi(32)"],
            &["fn to_int32("],
            &["fn to_uint32("],
            &["fn to_u32("],
        ],
        also: &[],
    },
    Fingerprint {
        name: "clz32",
        home: &["quench-runtime/src/staged/math.rs"],
        groups: &[
            &["leading_zeros()", "uint32"],
            &["leading_zeros()", "to_uint32"],
            &["fn clz32"],
        ],
        also: &[],
    },
    Fingerprint {
        name: "imul",
        home: &[
            "quench-runtime/src/staged/int_math.rs",
            "quench-runtime/src/staged/math.rs",
        ],
        groups: &[
            &["wrapping_mul", "i32"],
            &["wrapping_mul", "int32"],
            &["Imul", "wrapping_mul"],
            &["fn imul("],
            &["fn int_multiply("],
        ],
        also: &[],
    },
    Fingerprint {
        name: "canonical_nan",
        home: &["quench-runtime/src/staged/value_encoding.rs"],
        groups: &[
            &["0x7ff8"],
            &["0x7FF8"],
            &["NAN.to_bits()"],
            &["is_nan()", "CANONICAL_NAN"],
        ],
        also: &[],
    },
    Fingerprint {
        name: "int32_tag",
        home: &[
            "quench-runtime/src/staged/value_encoding.rs",
            "quench-runtime/src/staged/layout_offsets.rs",
        ],
        groups: &[
            &["INT_TAG", "=="],
            &["INT_TAG", "!="],
            &["INT_TAG", "^"],
            &["TAG_INT", "=="],
            &["TAG_INT", "^"],
        ],
        also: &[],
    },
    // SSOT 1 (TOD-2231): `===`/`==` decided by hand beside the staged `generic::decide` row: the
    // identical-but-not-NaN test, the `null == undefined` pair, the short-string record compare, and
    // the bodies that held them (now thin delegators to the staged rows, so no longer fingerprinted).
    Fingerprint {
        name: "equality",
        home: &["quench-runtime/src/staged/generic.rs"],
        groups: &[
            &["Relation::NotEqual", "CANONICAL_NAN"],
            &["Binary::And, left_nullish, right_nullish"],
            &["TAG_SHORT", "Relation::Equal"],
        ],
        also: &[],
    },
    // SSOT 3 (TOD-2233): `++`/`--` of a Number by hand (an int32 `checked_add(1)`, a binary64 on
    // overflow) beside the staged `numeric::increment` row.
    Fingerprint {
        name: "increment",
        home: &["quench-runtime/src/staged/numeric.rs"],
        groups: &[
            &["integer.checked_add(1)"],
            &["integer.checked_sub(1)"],
            &["fn increment_delta("],
            &["fn number_increment("],
        ],
        also: &[],
    },
    // SSOT 3: `Math.sqrt` of a Number word computed in place beside `FloatUnary::Sqrt`
    // (`math::float_primitive`).
    Fingerprint {
        name: "sqrt",
        home: &["quench-runtime/src/staged/math.rs"],
        groups: &[&[".sqrt().to_bits()"], &["f64::sqrt("]],
        also: &[],
    },
    // SSOT 3: ToInt32 of an integral Number by the 1.5 * 2^52 (2^52 + 2^51) rounding constant, beside
    // the staged `value::exact_int32`.
    Fingerprint {
        name: "exact_int32",
        home: &["quench-runtime/src/staged/value.rs"],
        groups: &[
            &["6755399441055744"],
            &["6_755_399_441_055_744"],
            &["fn exact_int32("],
        ],
        also: &[],
    },
    // SSOT 3: `charCodeAt` by hand (its own ToIntegerOrInfinity of the index, bounds test or unit read)
    // beside the staged `StringNative::CharCodeAt` row (`strings::concrete_char_code_at`, `builtins`).
    Fingerprint {
        name: "char_code_at",
        home: &[
            "quench-runtime/src/staged/strings.rs",
            "quench-runtime/src/staged/builtins.rs",
        ],
        groups: &[
            &["fn string_unit_index("],
            &["Value::number(f64::NAN)", "Value::number(unit"],
            &["index as u64 >= string.length"],
        ],
        also: &[],
    },
    // SSOT 3: NaN-box tag tests and int boxing written on the word (`x - FIRST_TAG >= TAG_SPAN`,
    // `v as u32 | INT_TAG`) beside the staged `value::is_double` and `value::int_word`.
    Fingerprint {
        name: "nan_box_tag",
        home: &[
            "quench-runtime/src/staged/value.rs",
            "quench-runtime/src/staged/value_encoding.rs",
        ],
        groups: &[
            &["wrapping_sub(FIRST_TAG)"],
            &["wrapping_sub(words::FIRST_TAG"],
            &["as u32) | INT_TAG"],
            &["fn is_double("],
            &["fn int_word("],
        ],
        also: &[],
    },
    // SSOT 3: ToUint8Clamp by another formula (clamp to `[0, u8::MAX]`, then round) beside the staged
    // `math::clamp_u8` that Concrete and the stencils run.
    Fingerprint {
        name: "clamp_u8",
        home: &["quench-runtime/src/staged/math.rs"],
        groups: &[
            &["f64::from(u8::MAX)"],
            &["u8::MAX as f64"],
            &["clamp(0.0, 255.0)"],
        ],
        also: &[],
    },
    // SSOT 3: int32 `+`/`-` of a Number operator wrapped by hand (a loop's closed forms) beside the
    // staged int32 arithmetic.
    Fingerprint {
        name: "int32_wrapping_arith",
        home: &[
            "quench-runtime/src/staged/int_math.rs",
            "quench-runtime/src/staged/numeric.rs",
        ],
        groups: &[
            &["NumberArithmetic::", "wrapping_add"],
            &["NumberArithmetic::", "wrapping_sub"],
        ],
        also: &[],
    },
    // SSOT 3: operator algebra (the bitwise family, commutation, the neutral operand, the float form)
    // written per tier instead of read from the rows. The b-jit's code table (`stencils/codes.rs`) is
    // the one copy kept until a staged home exists.
    Fingerprint {
        name: "op_algebra",
        home: &[
            "quench-runtime/src/staged/",
            "quench-bjit/stencils/codes.rs",
        ],
        groups: &[
            &["fn is_bitwise("],
            &["fn commutes("],
            &["fn neutral("],
            &["fn has_float_form("],
        ],
        also: &[],
    },
    // SSOT 15 (TOD-2244): ECMAScript WhiteSpace taken as Rust's `char::is_whitespace` plus U+FEFF, which
    // admits U+0085 and other spaces JS does not, beside the runtime's `is_ecma_whitespace_character`.
    // Scanned in the host crate too, whose `parseInt` trims this way.
    Fingerprint {
        name: "ecma_whitespace",
        home: &["quench-runtime/src/vm/primitives/whitespace.rs"],
        groups: &[
            &[".is_whitespace()", "'\\u{feff}'"],
            &[".is_whitespace()", "'\\u{FEFF}'"],
        ],
        also: &["quench/src"],
    },
];
