//! Typed row composition and static arm selection, independent of operation dispatch.
use super::Stage;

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
            $crate::staged::row::run_arm(|| $body)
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
            $crate::staged::row::arm_frame!($KIND, $body)
        } else {
            Step::Unresolved
        }
    };
}

pub(super) use {admitted_arm, arm_frame};
