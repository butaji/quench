//! Lua sequence length step (`SEQUENCE_LENGTH_ROW`) over stencil places.

use super::super::ArenaStage;
use super::super::elements::sequence_length;

/// Lua `#value` step (`SequenceLength`), run as its staged operation: its tagged int32 word,
/// `None` where it leaves at `miss`.
#[inline(always)]
pub(crate) fn step_sequence_length_of<S: ArenaStage>(
    stage: &mut S,
    value: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    sequence_length(stage, value, miss)
}
