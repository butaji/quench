//! Name, environment and iteration access as staged rows: the environment local reads and
//! writes, the arguments length, the global-name store and `typeof`, and the iteration and
//! spread steps. Each is one definition every tier runs; what runs guest code or the host's
//! binding rules (the generic iterator protocol, a store's TDZ and constant checks) is a
//! host step the frame answers or declines (`HostStepFrame::global_name`, `local_step`, `protocol`).
use super::{AllocKind, ArenaStage, callout::defining};
use super::op_kind::{self, kind_group};
use super::{NumericFrame, NumericStage, Register, Step};

#[cfg(not(stencil_build))]
#[path = "names/decoders.rs"]
mod decoders;
#[path = "names/globals.rs"]
mod globals;
#[path = "names/locals.rs"]
mod locals;
#[path = "names/routes.rs"]
mod routes;

#[cfg(not(stencil_build))]
pub(super) use decoders::decode;
pub(super) use routes::step_of;
#[cfg(not(stencil_build))]
pub use decoders::{GlobalLexicalAccess, global_lexical_access};
pub use super::name_types::{GlobalName, LocalStep, Protocol};

#[cfg(not(stencil_build))]
/// The bits of a `CloneEnv`'s immediate that name its clone plan: an environment window's record
/// (`dispatch_fast::specialize_environment_window`) carries its register count above them.
pub(crate) const ENVIRONMENT_CLONE_PLAN_MASK: u32 = u16::MAX as u32;

use super::captures::CaptureKinds_;
kind_group!(SpreadKinds_ = op_kind::kind_types::SpreadCall_, op_kind::kind_types::SuperCall_);

/// Define `destination` with a callout's word and fact.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn defined<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    read: Option<(S::Word, F::Fact)>,
) -> Step<S::Word, F::Control> {
    match read {
        Some((value, fact)) => {
            frame.write(stage, destination, value, fact);
            Step::Value(value)
        }
        None => Step::Unresolved,
    }
}

#[cfg(test)]
mod tests;
