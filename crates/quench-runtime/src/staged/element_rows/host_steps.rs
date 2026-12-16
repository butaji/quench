//! The element rows' host read a row takes where its dense arm leaves, decided in line before its
//! cold call so a frame without the step never hands itself over.

use crate::staged::ArenaStage;
use crate::staged::CallKind;
use super::super::{ElementFrame, NumericStage};
use crate::bytecode::Operand;

/// `base[key]` by the VM's own element step, once the dense arm and the key's int32 left it, where
/// the frame has one (`PropertyFrame::reads_index_host`): a frame without leaves here, in line, so
/// the cold step never takes it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn read_host<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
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
fn index_host_read<S: NumericStage + ArenaStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    object: S::Word,
    key: Operand,
    miss: S::Miss,
) -> Option<S::Word> {
    let key = frame.key_word(stage, key)?;
    stage.heap_read();
    stage.call(CallKind::Guest);
    frame.index_get_host(stage, object, key, miss)
}
