//! The staged meaning of each operation (`step`): one definition the interpreter runs with
//! `Concrete` and the tiers generate with `Emit`.
use super::*;

use super::row::admitted_arm;

/// The catch-all arm of a dispatcher for `$KIND` (`op_kind::outside` over group `$group`): `$body` for the kinds
/// that do not run the arms `$group` names, and `Unresolved` for those that do.
macro_rules! excluded_arm {
    ($KIND:ident, $group:ty, $body:expr) => {
        if const { $crate::staged::op_kind::outside::<$KIND, $group>() } {
            $crate::staged::row::arm_frame!($KIND, $body)
        } else {
            Step::Unresolved
        }
    };
}

#[path = "steps/arith.rs"]
mod arith;
#[path = "steps/calls.rs"]
mod calls;
#[cfg(not(stencil_build))]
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
#[path = "steps/run.rs"]
mod run;
#[path = "steps/values.rs"]
mod values;

#[cfg(stencil_build)]
pub(super) use {guards::guard_step_of, registers::register_step_of, values::value_step_of};
pub use arith::step_arith_of;
#[cfg(not(stencil_build))]
pub use dispatch::{step, step_of};
#[cfg(not(stencil_build))]
pub use run::run_op;
pub use guards::step_back_edge_of;

// Runtime rows select a family by opcode. Stencils already know the operation
// kind, so rustc need not read or track the runtime selection table for them.
#[cfg(not(stencil_build))]
#[path = "steps/runtime.rs"]
mod runtime;
#[cfg(not(stencil_build))]
pub use runtime::*;

pub use rows::{step_number_of, step_property_of};
#[cfg(stencil_build)]
pub(crate) use rows::{
    step_flow_of, step_generic_of, step_keyed_of, step_local_of, step_names_of,
    step_value_of,
};

/// The out-of-line step shards a frame's `STEP_SHARD` picks among.
#[cfg(not(stencil_build))]
const STEP_SHARDS: u8 = 4;

/// The shard index of `out_of_line::s2`, which the match names as a constant.
#[cfg(not(stencil_build))]
const SHARD_TWO: u8 = 2;

/// `step` out of line, for a generated row whose opcode has no family step (`RowStep::Full`): one instance per
/// stage and frame type rather than the whole interpreter inlined into every such row's instance (`row_step!`).
/// The instance sits in its frame type's shard module (`NumericFrame::STEP_SHARD`): all instances of one function
/// share one codegen unit, and four lane frame instances of ~110 KB each in one unit were one thread for 74 s at
/// the end of a hot numeric edit.
#[cfg(not(stencil_build))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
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

#[cfg(not(stencil_build))]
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
