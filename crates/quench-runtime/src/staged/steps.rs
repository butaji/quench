//! The staged meaning of each operation (`step`): one definition the interpreter runs with
//! `Concrete` and the tiers generate with `Emit`.
use super::*;

/// A stage interprets a row with only the effect capability it declares.
/// A pure row takes `()`. Composition threads the same capability in order.
pub trait Row<S: Stage> {
    type Input;
    type Output;
    type Effects;

    fn run(&self, stage: &mut S, input: Self::Input, effects: &mut Self::Effects) -> Self::Output;
}

/// Compose only where both the intermediate value and the effect capability agree.
pub struct Seq<A, B>(A, B);

#[cfg_attr(stencil_build, inline(always))]
#[cfg_attr(not(stencil_build), inline)]
pub fn seq<A, B>(first: A, second: B) -> Seq<A, B> {
    Seq(first, second)
}

impl<S: Stage, A, B> Row<S> for Seq<A, B>
where
    A: Row<S>,
    B: Row<S, Input = A::Output, Effects = A::Effects>,
{
    type Input = A::Input;
    type Output = B::Output;
    type Effects = A::Effects;

    #[cfg_attr(stencil_build, inline(always))]
    #[cfg_attr(not(stencil_build), inline)]
    fn run(&self, stage: &mut S, input: A::Input, effects: &mut A::Effects) -> B::Output {
        let next = self.0.run(stage, input, effects);
        self.1.run(stage, next, effects)
    }
}

/// Keep dynamic projections from paging in unrelated families. In
/// unoptimized builds a separate frame also bounds the stack used by
/// always-inlined row locals across nested guest and host calls.
#[cfg(not(stencil_build))]
#[inline(never)]
pub(super) fn run_arm<T>(arm: impl FnOnce() -> T) -> T {
    arm()
}

// Stencils have a static kind and never run the analysis projection.
// Select the frame policy before expanding the body into two copies.
#[cfg(stencil_build)]
macro_rules! arm_frame {
    ($kind:ty, $body:expr) => {
        $body
    };
}

#[cfg(not(stencil_build))]
macro_rules! arm_frame {
    ($kind:ty, $body:expr) => {
        if const { cfg!(quench_unoptimized) || <$kind as $crate::staged::op_kind::KindGroup>::OUTLINE_ARMS } {
            $crate::staged::steps::run_arm(|| $body)
        } else {
            $body
        }
    };
}

/// The arm of the operations of group `$group` that a dispatcher for `$KIND` admits (`op_kind::admits`): `$body`,
/// and `Unresolved` for a dispatcher that admits none of them: an operation of another kind is not this arm's.
macro_rules! admitted_arm {
    ($KIND:ident, $group:ty, $body:expr) => {
        if const { $crate::staged::op_kind::admits::<$KIND, $group>() } {
            $crate::staged::steps::arm_frame!($KIND, $body)
        } else {
            Step::Unresolved
        }
    };
}

pub(super) use {admitted_arm, arm_frame};

/// The catch-all arm of a dispatcher for `$KIND` (`op_kind::outside` over group `$group`): `$body` for the kinds
/// that do not run the arms `$group` names, and `Unresolved` for those that do.
macro_rules! excluded_arm {
    ($KIND:ident, $group:ty, $body:expr) => {
        if const { $crate::staged::op_kind::outside::<$KIND, $group>() } {
            $crate::staged::steps::arm_frame!($KIND, $body)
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
