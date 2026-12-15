//! The pointer and absent-capable equalities of a comparison's pair (`PairFact::Pointer`, `PairFact::Absent`). The frame
//! reads the pair's words in its representation (`ArithFrame::pointer_words`, `absent_words`); the shared rules decide
//! the equality: the word rule of `closed_words::pointer_equal` and the stage's absent-capable rules
//! (`NumericStage::absent_equal_words`, `absent_sentinel_words`).

use crate::bytecode::Operand;
use crate::staged::{closed_words, ArithFrame, NumericStage};

/// The words a pointer pair's frame reads (`ArithFrame::pointer_words`): two words compared by identity, and by their
/// contents where neither is nullish; or a Number-or-absent word and an absent sentinel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PointerWords<W> {
    Words { words: [W; 2], nullish: bool },
    Sentinel { number: W, maybe: bool, missing: W },
}

/// The equality of a pointer pair (`PairFact::Pointer`): the shared word rule over the frame's words and text contents
/// (`closed_words::pointer_equal`), or a Number against an absent sentinel (`NumericStage::absent_sentinel_words`).
#[cfg(not(stencil_build))]
pub(super) fn pointer_equal_of<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: [Operand; 2],
    strict: bool,
) -> Option<S::Cond> {
    match frame.pointer_words(stage, operands)? {
        PointerWords::Words { words, nullish } => {
            closed_words::pointer_equal(stage, words, (nullish, strict), |s, words| {
                frame.text_contents_equal(s, words)
            })
        }
        PointerWords::Sentinel {
            number,
            maybe,
            missing,
        } => stage.absent_sentinel_words(number, maybe, missing, strict),
    }
}

/// The equality of two absent-capable Numbers (`PairFact::Absent`): the frame's own rule where it holds one, else the
/// words it reads (`ArithFrame::absent_words`) under the stage's rule (`NumericStage::absent_equal_words`).
#[cfg(not(stencil_build))]
pub(super) fn absent_equal_of<S: NumericStage, F: ArithFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: [Operand; 2],
    strict: bool,
) -> Option<S::Cond> {
    if let Some(cond) = frame.absent_equal(stage, operands, strict) {
        return Some(cond);
    }
    let (words, maybe) = frame.absent_words(stage, operands)?;
    stage.absent_equal_words(words, maybe, strict)
}
