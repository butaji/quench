//! The element rows' VM steps: the host read, the general load and the keyed store a row takes
//! where its dense arm leaves, each decided in line before its cold call so a frame without the
//! step never hands itself over.

use super::super::{NumericFrame, NumericStage, Step};
use crate::bytecode::{Operand, Register};

/// `base[key]` by the VM's own element step, once the dense arm and the key's int32 left it, where
/// the frame has one (`PropertyFrame::reads_index_host`): a frame without leaves here, in line, so
/// the cold step never takes it.
#[inline(always)]
pub(super) fn read_host<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    object: S::Word,
    key: Operand,
    miss: S::Miss,
) -> Option<S::Word> {
    if !frame.reads_index_host() {
        return None;
    }
    index_host_read(stage, frame, object, key, miss)
}

/// `read_host`'s step.
#[cfg_attr(not(stencil_build), cold, inline(never))]
#[cfg_attr(stencil_build, inline(always))]
fn index_host_read<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    object: S::Word,
    key: Operand,
    miss: S::Miss,
) -> Option<S::Word> {
    let key = frame.key_word(stage, key)?;
    frame.index_get_host(stage, object, key, miss)
}

/// The VM's indexed read of `base[key]` into `destination`, which the frame takes where the dense
/// arm leaves it and it makes general loads (`NumericFrame::general_loads`): a frame that makes
/// none leaves here, in line, so the cold call never takes it.
#[inline(always)]
pub(super) fn load_element<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: (Operand, Operand),
    destination: Register,
) -> Step<S::Word, F::Control> {
    if !frame.general_loads() {
        return Step::Unresolved;
    }
    element_load_call(stage, frame, operands, destination)
}

/// `load_element`'s call-out.
#[cold]
#[cfg_attr(not(stencil_build), inline(never))]
#[cfg_attr(stencil_build, inline(always))]
fn element_load_call<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (base, key): (Operand, Operand),
    destination: Register,
) -> Step<S::Word, F::Control> {
    super::super::callout::calling(
        stage,
        frame,
        super::super::CallOut::LoadElement { base, key },
        Some(destination),
    )
}

/// The VM's keyed store of `object[index] = value`, which the frame takes where the dense arm
/// leaves it.
#[cold]
#[cfg_attr(not(stencil_build), inline(never))]
#[cfg_attr(stencil_build, inline(always))]
pub(super) fn store_element<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (object, index, value): (Register, Register, Register),
    strict: bool,
) -> Step<S::Word, F::Control> {
    super::super::callout::storing(
        stage,
        frame,
        super::super::CallOut::StoreElement {
            object,
            index,
            value,
            strict,
        },
    )
    .map_or(Step::Unresolved, Step::Value)
}
