//! Specialize the shared row once per operation kind. Spread the instances
//! across codegen units so edits to one row can reuse unrelated instances.
use super::operation::kind;
use super::*;

macro_rules! dispatch {
    ($($variant:ident => $name:ident,)+) => {
        impl<W, P> Operation<W, P> {
            /// The compile-time selector for this operation.
            pub const fn kind(&self) -> u16 {
                match self {
                    $(Self::$variant { .. } => kind::$name,)+
                }
            }
        }

        /// Choose the specialized row directly from the variant. Adding a
        /// variant without a selector makes both matches non-exhaustive.
        #[inline(always)]
        pub fn step_apart<S: NumericStage, F: NumericFrame<S>>(
            stage: &mut S,
            frame: &mut F,
            operation: Operation<S::Word, S::Proof>,
        ) -> Step<S::Word, F::Control> {
            let step = match &operation {
                $(Operation::$variant { .. } => const { shard::<{ kind::$name }, S, F>() },)+
            };
            step(stage, frame, operation)
        }
    };
}
kind::operation_kinds!(dispatch);

type RowStep<S, F> = fn(
    &mut S,
    &mut F,
    Operation<<S as super::machine::Machine>::Word, <S as Stage>::Proof>,
) -> Step<<S as super::machine::Machine>::Word, <F as Frame<S>>::Control>;

// Instances of the same generic function share a codegen unit. Choose one
// module at compile time, with the modulus derived from the module list.
macro_rules! shards {
    ($($module:ident),+ $(,)?) => {
        const fn shard<const K: u16, S: NumericStage, F: NumericFrame<S>>() -> RowStep<S, F> {
            let steps: &[RowStep<S, F>] = &[$($module::step::<K, S, F>),+];
            steps[K as usize % steps.len()]
        }

        $(mod $module {
            use super::*;

            #[inline(never)]
            pub(super) fn step<const K: u16, S: NumericStage, F: NumericFrame<S>>(
                stage: &mut S,
                frame: &mut F,
                operation: Operation<S::Word, S::Proof>,
            ) -> Step<S::Word, F::Control> {
                super::step_of::<K, S, F>(stage, frame, operation)
            }
        })+
    };
}
shards!(s0, s1, s2, s3, s4, s5, s6, s7);
