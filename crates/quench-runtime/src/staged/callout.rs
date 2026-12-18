//! The host steps a staged row leaves where its own words do not decide it, named as data, and the
//! row's step of a frame's answer. A frame answers each by a typed capability (`NumericFrame::general_binary`,
//! `field_load`, `HostStepFrame::protocol`, ...): the interpreter's frame by the VM's method, the lane's by its
//! fast arms, and a frame with no host declines.

use super::{Frame, NumericStage, Register, Step};

#[cfg(not(stencil_build))]
#[path = "callout/lowering.rs"]
mod lowering;
#[path = "callout/vocabulary.rs"]
mod vocabulary;
#[cfg(not(stencil_build))]
pub use lowering::HostStep;
pub use vocabulary::{GeneralBinary, KeyedStore, NamedStore, NumericUpdate};

/// The step of a frame's answer to an operation a row's words leave to it (`NumericFrame::general_binary`,
/// `general_unary`, `general_update`, `field_load`, a host step): its word, written to `destination` with its fact;
/// unresolved without one.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn defining<S: NumericStage, F: Frame<S>>(
    stage: &mut S,
    frame: &mut F,
    answer: Option<(S::Word, F::Fact)>,
    destination: Option<Register>,
) -> Step<S::Word, F::Control> {
    match answer {
        Some((value, fact)) => {
            if let Some(destination) = destination {
                frame.write(stage, destination, value, fact);
            }
            Step::Value(value)
        }
        None => Step::Unresolved,
    }
}
