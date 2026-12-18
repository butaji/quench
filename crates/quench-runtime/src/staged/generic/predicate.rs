//! The equality predicate of two words (`decide`): the state a pair settles under `===` or `==`,
//! and the Number, nullish and record classes that state tests.

use super::*;
use crate::staged::value::{Kind, is_kind};

/// `decide`'s states of a pair its words leave: the VM's (`OPEN`), apart, or two Numbers equal or not.
const OPEN: u64 = 0;
const NOT_OPEN: u64 = 1;
const NUMBERS_EQUAL: u64 = 2;

/// The equality predicate where the two words decide it: `(decided, equal)`. The same word is
/// equal unless it is NaN. For `===`, two words that are not identical are unequal unless the
/// words cannot tell: two heap values (strings and BigInts compare by content), two doubles (zero
/// and negative zero), or an int32 and a double (the same Number). For `==`, two distinct int32
/// words are unequal; `null` and `undefined` are equal under `==` only.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn decide<S: NumericStage, const STRICT: bool>(
    stage: &mut S,
    [left, right]: [S::Word; 2],
) -> (S::Cond, S::Cond) {
    finish_decide(
        stage,
        [left, right],
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            if STRICT {
                strict_apart_state(stage, [left, right])
            } else {
                loose_apart_state(stage, [left, right])
            }
        },
    )
}

/// The value-equality predicate (`BINARY_OP_VALUE_EQUAL` / `NOT_EQUAL`) where words decide it:
/// `(decided, equal)`. Identical words settle via `identical_state`; inline Numbers settle via
/// binary64 comparison; two heap cells or a legacy slot against an inline Number defer to the VM;
/// all other distinct pairs are apart.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn decide_value_equal<S: NumericStage>(
    stage: &mut S,
    [left, right]: [S::Word; 2],
) -> (S::Cond, S::Cond) {
    finish_decide(
        stage,
        [left, right],
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| value_equal_apart_state(stage, [left, right]),
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn finish_decide<S: NumericStage>(
    stage: &mut S,
    [left, right]: [S::Word; 2],
    apart: impl FnOnce(&mut S) -> S::Word,
) -> (S::Cond, S::Cond) {
    let gap = stage.sub(left, right);
    let identical = stage.eq_imm(gap, 0u64);
    // Identical words are settled first, by the one compare a C `==` makes (`identical_state`).
    let state = stage.choose(
        identical,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| identical_state(stage, left),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| apart(stage),
    );
    let decided = stage.ne_imm(state, OPEN);
    let equal = stage.eq_imm(state, NUMBERS_EQUAL);
    (decided, equal)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn value_equal_apart_state<S: NumericStage>(stage: &mut S, [left, right]: [S::Word; 2]) -> S::Word {
    let (left_int, right_int) = (is_kind(stage, left, Kind::Int32), is_kind(stage, right, Kind::Int32));
    let ints = stage.both(left_int, right_int);
    stage.choose(
        ints,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(NOT_OPEN),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            numbers_or(
                stage,
                [left, right],
                [left_int, right_int],
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| value_equal_non_number_state(stage, [left, right], [left_int, right_int]),
            )
        },
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn value_equal_non_number_state<S: NumericStage>(
    stage: &mut S,
    [left, right]: [S::Word; 2],
    [left_int, right_int]: [S::Cond; 2],
) -> S::Word {
    let (left_heap, right_heap) = (is_kind(stage, left, Kind::Heap), is_kind(stage, right, Kind::Heap));
    let both_heap = stage.both(left_heap, right_heap);
    let (left_double, right_double) = (is_kind(stage, left, Kind::Double), is_kind(stage, right, Kind::Double));
    let left_number = stage.either(left_int, left_double);
    let right_number = stage.either(right_int, right_double);
    let left_leg = is_kind(stage, left, Kind::LegacySlot);
    let left_legacy = stage.both(left_leg, right_number);
    let right_leg = is_kind(stage, right, Kind::LegacySlot);
    let right_legacy = stage.both(right_leg, left_number);
    let legacy_against_number = stage.either(left_legacy, right_legacy);
    let open = stage.either(both_heap, legacy_against_number);
    let (open_bit, apart) = (stage.constant(OPEN), stage.constant(NOT_OPEN));
    stage.select(open, open_bit, apart)
}

/// The state of an identical word: `NUMBERS_EQUAL` unless the word is NaN, which equals nothing.
/// Any NaN double, not only the canonical one: arithmetic keeps the NaN it makes
/// (`Value::from_float_bits64`), so a NaN is a double word whose magnitude is past infinity's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn identical_state<S: NumericStage>(stage: &mut S, left: S::Word) -> S::Word {
    let double = is_kind(stage, left, Kind::Double);
    let magnitude = stage.and_imm(left, crate::float_layout::BINARY64.magnitude_mask());
    let past_infinity = stage.ugt_imm(magnitude, f64::INFINITY.to_bits());
    let unordered = stage.both(double, past_infinity);
    let (equal, apart) = (stage.constant(NUMBERS_EQUAL), stage.constant(NOT_OPEN));
    stage.select(unordered, apart, equal)
}

/// `===` of a pair that is not identical. Two int32s are apart; two Numbers compare as binary64;
/// two records are apart, not being identical; two other heap values (strings, BigInts) are the
/// VM's; any other pair is apart.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn strict_apart_state<S: NumericStage>(stage: &mut S, [left, right]: [S::Word; 2]) -> S::Word {
    let (left_int, right_int) = (is_kind(stage, left, Kind::Int32), is_kind(stage, right, Kind::Int32));
    let ints = stage.both(left_int, right_int);
    stage.choose(
        ints,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(NOT_OPEN),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            numbers_or(
                stage,
                [left, right],
                [left_int, right_int],
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| strict_heap_state(stage, [left, right]),
            )
        },
    )
}

/// The strict state of a pair that is not two Numbers: two heap values that are not both records
/// are the VM's; any other pair is apart.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn strict_heap_state<S: NumericStage>(stage: &mut S, [left, right]: [S::Word; 2]) -> S::Word {
    let (left_heap, right_heap) = (is_kind(stage, left, Kind::Heap), is_kind(stage, right, Kind::Heap));
    let heap_pair = stage.both(left_heap, right_heap);
    let records = record_pair(stage, [left, right]);
    let open_records = stage.not(records);
    let open = stage.both(heap_pair, open_records);
    let (open_bit, apart) = (stage.constant(OPEN), stage.constant(NOT_OPEN));
    stage.select(open, open_bit, apart)
}

/// `==` of a pair that is not identical. Two int32s are apart; two nullish words are equal; a
/// nullish word against a primitive or a recorded object is apart, and against any other heap cell
/// it is the VM's (an [[IsHTMLDDA]] object, `compare::loosely_nullish`). Two Numbers compare as
/// binary64; two records are apart; any other pair is the VM's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn loose_apart_state<S: NumericStage>(stage: &mut S, [left, right]: [S::Word; 2]) -> S::Word {
    let (left_int, right_int) = (is_kind(stage, left, Kind::Int32), is_kind(stage, right, Kind::Int32));
    let ints = stage.both(left_int, right_int);
    stage.choose(
        ints,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(NOT_OPEN),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| loose_non_int_state(stage, [left, right], [left_int, right_int]),
    )
}

/// `==` of a pair that is not two int32s: nullish pairs are equal, a nullish word against another
/// word is `nullish_against_state`, and the rest are Numbers or records.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn loose_non_int_state<S: NumericStage>(
    stage: &mut S,
    [left, right]: [S::Word; 2],
    [left_int, right_int]: [S::Cond; 2],
) -> S::Word {
    let (left_nullish, right_nullish) = (nullish(stage, left), nullish(stage, right));
    let nullish_pair = stage.both(left_nullish, right_nullish);
    stage.choose(
        nullish_pair,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(NUMBERS_EQUAL),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let one_nullish = stage.either(left_nullish, right_nullish);
            stage.choose(
                one_nullish,
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| nullish_against_state(stage, [left, right], left_nullish),
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage| {
                    numbers_or(
                        stage,
                        [left, right],
                        [left_int, right_int],
                        #[cfg_attr(not(quench_unoptimized), inline(always))]
                        |stage| loose_records_state(stage, [left, right]),
                    )
                },
            )
        },
    )
}

/// The state of a nullish word against the word on the other side: apart where that word is a
/// primitive or a recorded object, else the VM's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn nullish_against_state<S: NumericStage>(
    stage: &mut S,
    [left, right]: [S::Word; 2],
    left_nullish: S::Cond,
) -> S::Word {
    let other = stage.select(left_nullish, right, left);
    let other_heap = is_kind(stage, other, Kind::Heap);
    let recorded = is_record(stage, other);
    let other_primitive = stage.not(other_heap);
    let settles = stage.either(other_primitive, recorded);
    let (apart, open) = (stage.constant(NOT_OPEN), stage.constant(OPEN));
    stage.select(settles, apart, open)
}

/// Two records are apart, not being identical; any other pair is the VM's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn loose_records_state<S: NumericStage>(stage: &mut S, [left, right]: [S::Word; 2]) -> S::Word {
    let records = record_pair(stage, [left, right]);
    let (apart, open) = (stage.constant(NOT_OPEN), stage.constant(OPEN));
    stage.select(records, apart, open)
}

/// Two Number words compare as binary64 (`number_state`); any other pair is `otherwise`'s state.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn numbers_or<S: NumericStage>(
    stage: &mut S,
    [left, right]: [S::Word; 2],
    [left_int, right_int]: [S::Cond; 2],
    otherwise: impl FnOnce(&mut S) -> S::Word,
) -> S::Word {
    let (left_double, right_double) = (is_kind(stage, left, Kind::Double), is_kind(stage, right, Kind::Double));
    let left_number = stage.either(left_int, left_double);
    let right_number = stage.either(right_int, right_double);
    let numbers = stage.both(left_number, right_number);
    stage.choose(
        numbers,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| number_state(stage, [left, right]),
        otherwise,
    )
}

/// The state of two Number words: `NUMBERS_EQUAL` where their binary64 values are equal, else `NOT_OPEN`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn number_state<S: NumericStage>(stage: &mut S, [left, right]: [S::Word; 2]) -> S::Word {
    let (left, right) = (number_bits(stage, left), number_bits(stage, right));
    let equal = stage.float_eq(left, right);
    let (equal_state, apart) = (stage.constant(NUMBERS_EQUAL), stage.constant(NOT_OPEN));
    stage.select(equal, equal_state, apart)
}

/// The binary64 word of Number word `bits`: an int32 widened, a double as it is.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn number_bits<S: NumericStage>(stage: &mut S, bits: S::Word) -> S::Word {
    let int = is_kind(stage, bits, Kind::Int32);
    stage.choose(
        int,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let payload = stage.narrow(bits);
            stage.i32_to_f64(payload)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.f64_from_bits(bits),
    )
}

/// Whether `bits` is a record: a direct object or a direct array.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn is_record<S: NumericStage>(stage: &mut S, bits: S::Word) -> S::Cond {
    let (object, array) = (is_kind(stage, bits, Kind::DirectObject), is_kind(stage, bits, Kind::DirectArray));
    stage.either(object, array)
}

/// Whether both words are records, which are equal only when identical.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn record_pair<S: NumericStage>(stage: &mut S, [left, right]: [S::Word; 2]) -> S::Cond {
    let (left_record, right_record) = (is_record(stage, left), is_record(stage, right));
    stage.both(left_record, right_record)
}

/// The canonical boolean of the pair's equality, negated for `!=` and `!==`; the VM's where the
/// words do not decide it. The instance of the operator's flags: the row names it once (`equality`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn equality_instance<S: NumericStage, F: ArithFrame<S>, const STRICT: bool, const NEGATED: bool>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    [left, right]: [Operand; 2],
) -> Step<S::Word, F::Control> {
    #[cfg(not(stencil_build))]
    if let Some(step) = stored_equality_hit::<S, F, STRICT, NEGATED>(stage, frame, destination, [left, right]) {
        return step;
    }
    match (frame.operand_word(stage, left), frame.operand_word(stage, right)) {
        (Some(left_word), Some(right_word)) => {
            equality_words::<S, F, STRICT, NEGATED>(stage, frame, destination, [left, right], [left_word, right_word])
        }
        _ => equality_fallback::<S, F, STRICT, NEGATED>(stage, frame, destination, [left, right]),
    }
}

/// The step a stored equality answers for the operands, where one does: the hit test `equality_instance` makes first.
#[cfg(not(stencil_build))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn stored_equality_hit<S: NumericStage, F: ArithFrame<S>, const STRICT: bool, const NEGATED: bool>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    [left, right]: [Operand; 2],
) -> Option<Step<S::Word, F::Control>> {
    crate::staged::compare::stored_equality(
        stage,
        frame,
        destination,
        [left, right],
        Comparison::Equality { strict: STRICT, negated: NEGATED },
    )
}

/// `equality_instance` of operands whose words do not decide the pair: the VM's equality.
#[cfg_attr(stencil_build, inline(always))]
#[cfg_attr(not(stencil_build), cold, inline(never))]
fn equality_fallback<S: NumericStage, F: ArithFrame<S>, const STRICT: bool, const NEGATED: bool>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    [left, right]: [Operand; 2],
) -> Step<S::Word, F::Control> {
    let call = GeneralBinary {
        operator: equality_binary_operator(STRICT, NEGATED),
        left,
        right,
    };
    equality_by_vm(stage, frame, destination, call)
}

/// The canonical boolean of `words` under `equality_instance`'s flags, written to `destination`;
/// the VM's equality where the words do not decide it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn equality_words<S: NumericStage, F: ArithFrame<S>, const STRICT: bool, const NEGATED: bool>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    [left, right]: [Operand; 2],
    words: [S::Word; 2],
) -> Step<S::Word, F::Control> {
    let decided = decide::<S, STRICT>(stage, words);
    finish_equality_words::<S, F, NEGATED>(
        stage,
        frame,
        destination,
        [left, right],
        decided,
        equality_binary_operator(STRICT, NEGATED),
    )
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn finish_equality_words<S: NumericStage, F: ArithFrame<S>, const NEGATED: bool>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    [left, right]: [Operand; 2],
    (decided, equal): (S::Cond, S::Cond),
    operator: u32,
) -> Step<S::Word, F::Control> {
    let result = if NEGATED { stage.not(equal) } else { equal };
    let (decision, fact) = frame.boolean(stage, result);
    let call = GeneralBinary {
        operator,
        left,
        right,
    };
    let Some(value) = decided_equality(stage, frame, (decided, decision), call) else {
        return Step::Unresolved;
    };
    frame.write(stage, destination, value, fact);
    Step::Value(value)
}

/// `left` value-equals `right` (negated when `NEGATED`): registers settle inline Numbers,
/// identical words and primitive pairs; two heap cells or misses call the VM's value equality.
#[allow(dead_code)]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn value_equality<S: NumericStage, F: ArithFrame<S>, const NEGATED: bool>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    operands: [Operand; 2],
) -> Step<S::Word, F::Control> {
    #[cfg(not(stencil_build))]
    if let Some(step) = crate::staged::compare::stored_equality(
        stage,
        frame,
        destination,
        operands,
        Comparison::ValueEquality { negated: NEGATED },
    ) {
        return step;
    }
    let operator = crate::staged::compare::value_equality_operator(NEGATED);
    match (frame.operand_word(stage, operands[0]), frame.operand_word(stage, operands[1])) {
        (Some(left_word), Some(right_word)) => {
            let decided = decide_value_equal(stage, [left_word, right_word]);
            finish_equality_words::<S, F, NEGATED>(
                stage,
                frame,
                destination,
                operands,
                decided,
                operator,
            )
        }
        _ => equality_by_vm(
            stage,
            frame,
            destination,
            GeneralBinary {
                operator,
                left: operands[0],
                right: operands[1],
            },
        ),
    }
}

/// `equality_instance` of the flags `(strict, negated)` the decode gave the row.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn equality<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    operands: [Operand; 2],
    (strict, negated): (bool, bool),
) -> Step<S::Word, F::Control> {
    match (strict, negated) {
        (false, false) => equality_instance::<S, F, false, false>(stage, frame, destination, operands),
        (false, true) => equality_instance::<S, F, false, true>(stage, frame, destination, operands),
        (true, false) => equality_instance::<S, F, true, false>(stage, frame, destination, operands),
        (true, true) => equality_instance::<S, F, true, true>(stage, frame, destination, operands),
    }
}

/// The word of an equality `decided` settles as `decision`; where it does not, the VM's equality, which
/// may leave (`None`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn decided_equality<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (decided, decision): (S::Cond, S::Word),
    call: GeneralBinary,
) -> Option<S::Word> {
    stage.choose_leaving(
        decided,
        #[inline(always)] |_| Some(decision),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| frame.general_binary(stage, call).map(|(word, _)| word),
    )
}

/// An equality whose operands the words do not hold (a constant, a field or a local): the VM's
/// equality where the frame takes it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn equality_by_vm<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    call: GeneralBinary,
) -> Step<S::Word, F::Control> {
    if !frame.general_operators() {
        return Step::Unresolved;
    }
    stage.call(CallKind::Guest);
    let answer = frame.general_binary(stage, call);
    crate::staged::callout::defining(stage, frame, answer, Some(destination))
}
