//! The compile budget of the liveness-based finishing passes: move coalescing and register
//! roots.
//!
//! These passes cost about 250 instructions of compiler work per bytecode instruction each,
//! and a function's finishing runs about a dozen of them (a 17K-instruction function took
//! 120M instructions to finish, 7K per bytecode instruction, x86_64 `experiment`,
//! 2026-11-13). Coalescing saves a few percent of a body's dispatches, and a body without a
//! backward jump runs each instruction once per call, so on a body this long it repays its
//! cost only after a few hundred calls: such a body is generated straight-line code, called a
//! handful of times. A body with a loop is not bounded this way: the loop is what repeats.
//! Past the budget the passes decline, which every consumer already reads as "no liveness":
//! the code keeps its moves and its root map is the conservative all-live one. The lowering
//! of locals to registers is not budgeted: it saves a dispatch's work per local access, and
//! skipping it made the four 8K-17K-instruction functions of an Air run 25% dearer to run
//! (warm, 1943M to 2054M instructions).

use crate::bytecode::Function;

/// The instructions a function without a backward jump may have before its optional
/// finishing passes decline.
pub(crate) const STRAIGHT_LINE_LIMIT: usize = 4096;

/// Whether `function` is within the budget: short, or looping.
pub(crate) fn admits(function: &Function) -> bool {
    function.code.len() <= STRAIGHT_LINE_LIMIT || function.loops()
}

#[cfg(test)]
#[path = "budget/tests.rs"]
mod tests;
