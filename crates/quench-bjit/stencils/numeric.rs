//! The Number rows over tagged `Value` words: one stencil per (kind, destination, operands,
//! speculate) combination, compiled by LLVM from the runtime's own rows. Every row that the
//! interpreter decodes to a staged `Operation` runs that operation's step over the stencil's
//! operand places (`places.rs`): arithmetic, relations, bitwise, negation and the Number-valued
//! moves, jumps, truthiness and polls. What this file adds is the dispatch from a row's codes to
//! those operations (which representation a place's proof asks for), and the rows that have no
//! staged operation: the guard that proves a representation and the tag of a fresh int slot.
//!
//! A row computes into `Out`: continue at the next row, branch to the taken successor, or leave
//! through exit 0 with the registers as they were at the row's start (every proof comes before
//! any write to a pinned register).

use crate::bytecode::Operand;
use crate::codes::*;
use crate::places::{DEST, LEFT, Places, RIGHT, finish, read_place, widen};
use crate::staged::{
    ArithFrame, ArithmeticMode, Concrete, Domain, Frame, Int32, NegativeZero,
    NumberOperation, NumberProof, Overflow, Step, TruthRule, numeric,
};
use crate::typed_ir::Rep;
use crate::vm::operations::{
    I32BitwiseStage, NumberArithmetic, NumberBitwise, NumberRelation, NumberUnary,
    number_bitwise_f64_result,
};
use crate::words::*;

#[macro_use]
#[path = "numeric_modules.rs"]
mod numeric_modules;

/// The outcome of a staged step that decides a branch: the taken successor where the frame took
/// the branch, the next row where it did not, and an exit where the step left.
#[inline(always)]
#[cfg(not(stencil_linear))]
fn branched<V: crate::places::View>(decided: Step<u64, ()>, frame: Places<V>) -> Out {
    match decided {
        Step::Control(()) if frame.taken => Out::Taken(frame.s),
        Step::Control(()) => Out::Next(frame.s),
        _ => Out::Exit(frame.s),
    }
}

/// The arithmetic mode of kind `K` (`is_exact`).
pub(crate) const fn mode_of(kind: u8) -> ArithmeticMode {
    if is_exact(kind) { ArithmeticMode::Exact } else { ArithmeticMode::Canonical }
}

macro_rules! dispatch {
    ($($module:ident $label:literal $path:literal { $($kind:pat => $run:expr,)+ })+) => {
        $(
            #[cfg(stencil_family = $label)]
            #[path = $path]
            mod $module;
        )+

        #[inline(always)]
        pub(crate) fn run<const K: u8, const DOUBLE: bool, const SPEC: bool, const NUMBER_FALLBACK: bool>(
            s: S, d: u8, a: u8, b: u8,
        ) -> Out {
            let frame = Places::at(s, d, a, b);
            dispatch_static! { K,
                $($(#[cfg(stencil_family = $label)] $kind => $run(frame),)+)+
                _ => unreachable!(),
            }
        }
    };
}
numeric_modules!(dispatch);
