//! The staged meaning of each operation (`step`): one definition the interpreter runs with
//! `Concrete` and the tiers generate with `Emit`.
use super::*;

/// The body of a dispatcher's arm. Unoptimized (`cfg(quench_unoptimized)`), each arm is a frame of
/// its own: LLVM keeps every always-inlined row's locals apart without optimization, so one frame
/// holding them all would take megabytes, and a guest call nested in a host call would overflow
/// the stack. Optimized, the arm is pasted in place.
#[cfg(quench_unoptimized)]
macro_rules! arm_frame {
    ($body:expr) => {
        (|| $body)()
    };
}
#[cfg(not(quench_unoptimized))]
macro_rules! arm_frame {
    ($body:expr) => {
        $body
    };
}

/// The arm of the operations of group `$group` that a dispatcher for `$KIND` admits (`op_kind::admits`): `$body`,
/// and `Unresolved` for a dispatcher that admits none of them: an operation of another kind is not this arm's.
macro_rules! admitted_arm {
    ($KIND:ident, $group:ty, $body:expr) => {
        if const { super::op_kind::admits::<$KIND, $group>() } {
            arm_frame!($body)
        } else {
            Step::Unresolved
        }
    };
}

/// `admitted_arm` of a dispatcher whose arms yield `Option<()>` (a held guard): `None` where it admits none of them.
macro_rules! admitted_held_arm {
    ($KIND:ident, $group:ty, $body:expr) => {
        if const { super::op_kind::admits::<$KIND, $group>() } {
            arm_frame!($body)
        } else {
            None
        }
    };
}

/// The catch-all arm of a dispatcher for `$KIND` (`op_kind::outside` over group `$group`): `$body` for the kinds
/// that do not run the arms `$group` names, and `Unresolved` for those that do.
macro_rules! excluded_arm {
    ($KIND:ident, $group:ty, $body:expr) => {
        if const { super::op_kind::outside::<$KIND, $group>() } {
            arm_frame!($body)
        } else {
            Step::Unresolved
        }
    };
}

#[path = "steps/arith.rs"]
mod arith;
#[path = "steps/calls.rs"]
mod calls;
#[path = "steps/dispatch.rs"]
mod dispatch;
#[path = "steps/guards.rs"]
mod guards;
#[path = "steps/locals.rs"]
mod locals;
#[path = "steps/registers.rs"]
mod registers;
#[path = "steps/rows.rs"]
mod rows;
#[cfg(not(stencil_build))]
mod run;
#[path = "steps/values.rs"]
mod values;

pub use arith::step_arith_of;
pub use dispatch::{step, step_of};
pub use guards::step_back_edge_of;

// Runtime rows select a family by opcode. Stencils already know the operation
// kind, so rustc need not read or track the runtime selection table for them.
#[cfg(not(stencil_build))]
#[path = "steps/runtime.rs"]
mod runtime;
#[cfg(not(stencil_build))]
pub use runtime::*;

pub use rows::step_number_of;
#[cfg(not(stencil_build))]
pub use run::run_op;
#[cfg(stencil_build)]
pub(crate) use rows::{
    step_flow_of, step_generic_of, step_keyed_of, step_local_of, step_names_of, step_property_of,
    step_value_of,
};

/// The out-of-line step shards a frame's `STEP_SHARD` picks among.
const STEP_SHARDS: u8 = 4;

/// The shard index of `out_of_line::s2`, which the match names as a constant.
const SHARD_TWO: u8 = 2;

/// `step` out of line, for a generated row whose opcode has no family step (`RowStep::Full`): one instance per
/// stage and frame type rather than the whole interpreter inlined into every such row's instance (`row_step!`).
/// The instance sits in its frame type's shard module (`NumericFrame::STEP_SHARD`): all instances of one function
/// share one codegen unit, and four lane frame instances of ~110 KB each in one unit were one thread for 74 s at
/// the end of a hot numeric edit.
#[inline(always)]
pub fn step_out_of_line<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    let shard: fn(&mut S, &mut F, Operation<S::Word, S::Proof>) -> Step<S::Word, F::Control> = const {
        match F::STEP_SHARD % STEP_SHARDS {
            0 => out_of_line::s0::step,
            1 => out_of_line::s1::step,
            SHARD_TWO => out_of_line::s2::step,
            _ => out_of_line::s3::step,
        }
    };
    shard(stage, frame, operation)
}

mod out_of_line {
    use super::*;
    macro_rules! shards { ($($shard:ident)*) => { $(pub(super) mod $shard {
        use super::*;
        #[inline(never)]
        pub(in super::super) fn step<S: NumericStage + ArenaStage, F: NumericFrame<S>>(stage: &mut S, frame: &mut F, operation: Operation<S::Word, S::Proof>) -> Step<S::Word, F::Control> {
            super::super::step(stage, frame, operation)
        }
    })* }; }
    shards!(s0 s1 s2 s3);
}
