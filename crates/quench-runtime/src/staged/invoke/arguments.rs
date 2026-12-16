//! The argument window of a direct call: the callee's registers filled from the bound function's
//! arguments the plan folded, then the call's own (`fill_call`).

use super::CallFrame;
use crate::staged::plan::DirectPlan;
use crate::staged::protocol::fill_call;
use crate::staged::{Arguments, Invocation, Passed, Stage, word_bytes};

/// The callee's window at `top` of `registers` words, filled from the bound function's arguments
/// the plan folded, then the call's: a window of the caller's file, or the registers of the list
/// the frame resolves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::staged) fn fill_arguments<S: Stage, F: CallFrame<S>>(
    stage: &mut S,
    frame: &F,
    file: S::Word,
    top: S::Word,
    (site, plan, registers): (&Invocation, &DirectPlan, u16),
) -> Option<()> {
    let constants: &[u64] = match plan.bound {
        Some(bound) => frame.call_constants(bound.arguments)?,
        None => &[],
    };
    // A bound function's arguments come first; else the words the frame read from their places.
    let (prefix, held) = match frame.call_words() {
        Some(words) if constants.is_empty() => (words, words.len() as u16),
        _ => (constants, 0),
    };
    let passed = match site.arguments {
        Arguments::Window { first, count } if held <= count => Passed::Window {
            arguments: stage.add_imm(file, word_bytes(first.raw() + held)),
            count: count - held,
        },
        Arguments::Window { .. } => return None,
        Arguments::List(list) if held == 0 => Passed::List {
            file,
            registers: frame.call_list(list)?,
        },
        Arguments::List(_) => return None,
    };
    fill_call(stage, top, prefix, passed, registers);
    Some(())
}
