//! The rules the residual emitter (`quench::aot::residual`) runs over its scalar machine: the words a dynamic value's
//! identity and optional int32, string compares, and the record and length checks of heap construction are made of.
//! Each is written once over `MachineScalar`'s primitives, so the emitter projects it and holds no emission of its own.
//! Only this module calls the primitives (`Staged::WITNESS`); the emitter's blocks, branches and edge calls stay its own,
//! around the words these rules return.
use super::machine::{Binary, Lane, MachineScalar, Relation, Staged, Unary};
use super::residual_word as word;

/// The sum of two binary64 words (`index` and `offset` of an argument's position).
pub fn float_add<M: MachineScalar>(m: &mut M, a: M::Word, b: M::Word) -> M::Word {
    m.raw_binary(Staged::WITNESS, Binary::FloatAdd, a, b)
}

/// Whether `a` is below `b` as unsigned words.
pub fn unsigned_less<M: MachineScalar>(m: &mut M, a: M::Word, b: M::Word) -> M::Word {
    m.raw_compare(Staged::WITNESS, Relation::UnsignedLess, a, b)
}

/// Whether `a`, a signed word, is at least `bits`.
pub fn signed_at_least<M: MachineScalar>(m: &mut M, a: M::Word, bits: i64) -> M::Word {
    m.raw_compare_imm(Staged::WITNESS, Relation::SignedGreaterEqual, a, bits)
}

/// `value` rounded up past `mask` and cleared of its bits: `(word + mask) & !mask`.
pub fn tag_aligned<M: MachineScalar>(m: &mut M, value: M::Word, mask: i64) -> M::Word {
    let raised = m.raw_binary_imm(Staged::WITNESS, Binary::Add, value, mask);
    m.raw_binary_imm(Staged::WITNESS, Binary::And, raised, !mask)
}

/// `value` less `tag`: the address a tagged word holds, untagged.
pub fn untag<M: MachineScalar>(m: &mut M, value: M::Word, tag: i64) -> M::Word {
    m.raw_binary_imm(Staged::WITNESS, Binary::Sub, value, tag)
}

/// Whether `flag` is nonzero.
pub fn is_nonzero<M: MachineScalar>(m: &mut M, flag: M::Word) -> M::Word {
    m.raw_compare_imm(Staged::WITNESS, Relation::NotEqual, flag, 0)
}

/// The dynamic word of the optional int32 `optional`: its Number where `present` holds it, `null`'s word where it is
/// `null_int32`, else `undefined_word`. `present` is the flag that the int32 is present.
pub fn boxed_optional<M: MachineScalar>(
    m: &mut M,
    optional: M::Word,
    present: M::Word,
    null_int32: i64,
    undefined_word: i64,
) -> M::Word {
    let number = m.raw_unary(Staged::WITNESS, Unary::FromSigned(Lane::F64), optional);
    let boxed = word::boxed_number(m, number);
    let null = m.raw_compare_imm(Staged::WITNESS, Relation::Equal, optional, null_int32);
    let null_word = m.raw_const(Staged::WITNESS, Lane::I64, word::NULL_WORD);
    let undefined = m.raw_const(Staged::WITNESS, Lane::I64, undefined_word);
    let absent = m.raw_select(Staged::WITNESS, null, null_word, undefined);
    m.raw_select(Staged::WITNESS, present, boxed, absent)
}

/// The flag that `boxed` holds a string value, and the word a string compare takes for it: `boxed`'s units where it
/// holds one, else `string` (which then compares with itself, the tag test answering).
pub fn string_units<M: MachineScalar>(
    m: &mut M,
    boxed: M::Word,
    string: M::Word,
) -> (M::Word, M::Word) {
    let is = word::is_tagged(m, boxed, word::STRING_TAG);
    let units = untag(m, boxed, word::STRING_TAG);
    let compared = m.raw_select(Staged::WITNESS, is, units, string);
    (is, compared)
}

/// Whether a string compare holds: the value is a string (`is`) and its compare's `equal` flag is set.
pub fn string_equal<M: MachineScalar>(m: &mut M, is: M::Word, equal: M::Word) -> M::Word {
    let equal = is_nonzero(m, equal);
    m.raw_binary(Staged::WITNESS, Binary::And, is, equal)
}

/// The two flags of whether the dynamic words `left` and `right` are strictly equal, before any string compare: `quick`
/// is the answer where no string compare is needed (the Number or identity compare), and `compared` is set where both
/// are strings whose units differ, the case that calls the string edge to compare them.
pub fn identical_words<M: MachineScalar>(
    m: &mut M,
    left: M::Word,
    right: M::Word,
) -> (M::Word, M::Word) {
    let same = word::same(m, left, right);
    let right_number_word = word::is_number(m, right);
    let right_number = word::unboxed_number(m, right);
    let numbers_equal = word::number_equal(m, left, right_number);
    let quick = m.raw_select(Staged::WITNESS, right_number_word, numbers_equal, same);
    let strings = [left, right].map(|held| word::is_tagged(m, held, word::STRING_TAG));
    let both_strings = m.raw_binary(Staged::WITNESS, Binary::And, strings[0], strings[1]);
    let apart = m.raw_compare(Staged::WITNESS, Relation::NotEqual, left, right);
    let compared = m.raw_binary(Staged::WITNESS, Binary::And, both_strings, apart);
    (quick, compared)
}
