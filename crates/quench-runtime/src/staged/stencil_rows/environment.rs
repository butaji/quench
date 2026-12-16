//! The environment and name rows of a stencil: a capture slot, an environment slot, a global name, and
//! the add and naming sites. Each row's operation is built here from the stencil's operands and run as
//! the row's own family step.

use crate::bytecode::Atom;
use crate::staged::op_kind::KindGroup;
use super::super::add::Edge;
use super::super::object::Form;
use super::super::steps::step_names_of;
use super::super::heap::heap_step_of;
use super::super::{NumericFrame, NumericStage, Operation, Step};
use crate::bytecode::Register;

/// The depth-0 capture slot 0 read into `destination` (`LoadCapture`), run as its names step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_capture_read_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
) -> Step<S::Word, F::Control> {
    let operation = Operation::LoadCapture {
        destination,
        depth: 0,
        slot: 0,
        root: false,
    };
    step_names_of::<KIND, _, _>(stage, frame, operation)
}

/// The depth-0 capture slot 0 stored from `source` (`StoreCapture`), run as its names step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_capture_store_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Register,
) -> Step<S::Word, F::Control> {
    let operation = Operation::StoreCapture {
        source,
        depth: 0,
        slot: 0,
    };
    step_names_of::<KIND, _, _>(stage, frame, operation)
}

/// The environment window's slot 0 read into `destination` (`LoadEnvLocal`), run as its names step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_env_read_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
) -> Step<S::Word, F::Control> {
    let operation = Operation::LoadEnvLocal {
        destination,
        slot: 0,
    };
    step_names_of::<KIND, _, _>(stage, frame, operation)
}

/// The environment window's slot 0 stored from `source` (`StoreEnvLocal`; `initialize` where the store
/// is the binding's declaration), run as its names step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_env_store_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Register,
    initialize: bool,
) -> Step<S::Word, F::Control> {
    let operation = Operation::StoreEnvLocal {
        source,
        slot: 0,
        result: None,
        initialize,
    };
    step_names_of::<KIND, _, _>(stage, frame, operation)
}

/// The global name read into `destination` with no receiver (`LoadName`): the frame's binding, global or
/// lexical, answers it. Run by the names step of a stencil row.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn name_read_row(destination: Register) -> Operation<u64, ()> {
    Operation::LoadName {
        destination,
        atom: Atom::from_raw(0),
        site: 0,
        receiver: None,
        proof: (),
    }
}

/// The store of `source` to the global name (`GlobalWrite`, not initializing): the frame's binding,
/// global or lexical, answers where it lands. Run by the names step of a stencil row.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn global_write_row(source: Register) -> Operation<u64, ()> {
    Operation::GlobalWrite {
        source,
        atom: Atom::from_raw(0),
        site: 0,
        initialize: false,
    }
}

/// The add of `value` to `object` along `edge` (`AddSite`, `link` for a chained add), run as its step:
/// whether the add was admitted.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step_add_site_of<KIND: KindGroup, S: NumericStage + crate::staged::ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    object: S::Word,
    edge: Edge<S::Word>,
    link: Option<S::Word>,
    form: Form,
    value: S::Word,
) -> bool {
    let operation = Operation::AddSite {
        object,
        edge,
        link,
        form,
        value,
    };
    matches!(
        heap_step_of::<KIND, _, _>(stage, frame, operation),
        Step::Value(_)
    )
}
