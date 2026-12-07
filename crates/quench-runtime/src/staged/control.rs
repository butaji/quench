//! The staged `typeof`: the name index of a value its own word decides, written once for the
//! interpreter and every tier.

use super::*;

use super::value::{direct_typeof_index, immediate_typeof_index, may_be_undetectable};
use crate::value::ValueLayout;

/// The `typeof` name index (int32) of `source`, into `destination`, where the value's word decides
/// it (`name_word`).
#[inline(always)]
pub(super) fn typeof_index<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
) -> Step<S::Word, F::Control> {
    let bits = frame.tagged(stage, source);
    let Some(name) = name_word(stage, frame, bits) else {
        return Step::Unresolved;
    };
    let name = stage.narrow(name);
    let result = frame.int_result(stage, name);
    let fact = frame.int_fact();
    frame.write(stage, destination, result, fact);
    Step::Value(result)
}

/// `typeof source` tested against the name at `index` in `TYPEOF_NAMES`, negated where `negated`
/// (`typeof x === "name"`): the boolean where the value's name is known (`name_word`).
#[inline(always)]
pub(super) fn typeof_test<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
    index: u64,
    negated: bool,
) -> Step<S::Word, F::Control> {
    let bits = frame.tagged(stage, source);
    let Some(name) = name_word(stage, frame, bits) else {
        return Step::Unresolved;
    };
    let named = stage.eq_imm(name, index);
    let holds = if negated { stage.not(named) } else { named };
    let (word, fact) = frame.boolean(stage, holds);
    frame.write(stage, destination, word, fact);
    Step::Value(word)
}

/// `typeof source` as its result string, into `destination`: the frame's interned string of the
/// name `name_word` gives (`Frame::typeof_string`).
#[inline(always)]
pub(super) fn typeof_string<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    source: Register,
) -> Step<S::Word, F::Control> {
    let bits = frame.tagged(stage, source);
    let Some(name) = name_word(stage, frame, bits) else {
        return Step::Unresolved;
    };
    let Some((text, fact)) = frame.typeof_string(stage, name) else {
        return Step::Unresolved;
    };
    frame.write(stage, destination, text, fact);
    Step::Value(text)
}

/// The `typeof` name index of the word `bits` as a word of the form `immediate_typeof_index`
/// yields: an immediate's by its tag class, a direct family's by its family (`direct_typeof_index`),
/// and a legacy slot's, which may be the IsHTMLDDA object (`may_be_undetectable`), by the kind the
/// frame proves of its cell (`Frame::type_of`). `None` where none decides, which leaves at the miss edge.
#[inline(always)]
fn name_word<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    bits: S::Word,
) -> Option<S::Word> {
    let miss = frame.miss();
    let tag = stage.and_imm(bits, ValueLayout::TAG_MASK);
    let heap = stage.eq_imm(tag, ValueLayout::HEAP_TAG);
    stage.choose_leaving(
        heap,
        #[inline(always)]
        |stage| {
            let celled = may_be_undetectable(stage, bits);
            stage.choose_leaving(
                celled,
                #[inline(always)]
                |stage| {
                    let kind = frame.type_of(stage, bits)?;
                    Some(stage.constant(kind.index()))
                },
                #[inline(always)]
                |stage| Some(direct_typeof_index(stage, bits)),
            )
        },
        #[inline(always)]
        |stage| immediate_typeof_index(stage, bits, miss),
    )
}
