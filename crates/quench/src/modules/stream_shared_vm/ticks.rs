//! The operations a stream schedules with `process.nextTick`: the host operation each is, and
//! the Node function it runs.

use quench_runtime::{RootId, RootedError};

use crate::host::shared_vm::{MarkedOperation, marked_operation as mark};
use crate::modules::js::Context;

/// Operations a stream schedules with `process.nextTick`, each a host function made once.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tick {
    EmitReadable,
    MaybeReadMore,
    ReadZero,
    UpdateReadableListening,
    Resume,
    EndReadable,
    EndWritable,
    OnWriteError,
    AfterWrite,
    AfterWriteBatch,
    FinishIfNeeded,
    Finish,
    ErrorBuffer,
    EmitErrorClose,
    EmitClose,
    EmitError,
    Construct,
    EmitCloseLegacy,
    EmitErrorCloseLegacy,
}

impl Tick {
    pub(super) const ALL: [Self; 19] = [
        Self::EmitReadable,
        Self::MaybeReadMore,
        Self::ReadZero,
        Self::UpdateReadableListening,
        Self::Resume,
        Self::EndReadable,
        Self::EndWritable,
        Self::OnWriteError,
        Self::AfterWrite,
        Self::AfterWriteBatch,
        Self::FinishIfNeeded,
        Self::Finish,
        Self::ErrorBuffer,
        Self::EmitErrorClose,
        Self::EmitClose,
        Self::EmitError,
        Self::Construct,
        Self::EmitCloseLegacy,
        Self::EmitErrorCloseLegacy,
    ];
}

/// Each tick's host operation and the Node function it runs, in `Tick` order.
fn operations() -> [(MarkedOperation, &'static str); Tick::ALL.len()] {
    [
        (mark!("streamTickEmitReadable"), "emitReadable_"),
        (mark!("streamTickMaybeReadMore"), "maybeReadMore_"),
        (mark!("streamTickReadZero"), "nReadingNextTick"),
        (
            mark!("streamTickUpdateReadableListening"),
            "updateReadableListening",
        ),
        (mark!("streamTickResume"), "resume_"),
        (mark!("streamTickEndReadable"), "endReadableNT"),
        (mark!("streamTickEndWritable"), "endWritableNT"),
        (mark!("streamTickOnWriteError"), "onwriteError"),
        (mark!("streamTickAfterWrite"), "afterWrite"),
        (mark!("streamTickAfterWriteTick"), "afterWriteTick"),
        (mark!("streamTickFinishIfNeeded"), ""),
        (mark!("streamTickFinish"), "finish"),
        (mark!("streamTickErrorBuffer"), "errorBuffer"),
        (mark!("streamTickEmitErrorClose"), "emitErrorCloseNT"),
        (mark!("streamTickEmitClose"), "emitCloseNT"),
        (mark!("streamTickEmitError"), "emitErrorNT"),
        (mark!("streamTickConstruct"), "constructNT"),
        (mark!("streamTickEmitCloseLegacy"), "emitCloseLegacy"),
        (
            mark!("streamTickEmitErrorCloseLegacy"),
            "emitErrorCloseLegacy",
        ),
    ]
}

/// Retains each tick's host function, in `Tick` order.
pub(super) fn retain_ticks(c: &mut Context<'_>) -> Result<[RootId; Tick::ALL.len()], RootedError> {
    let undefined = c.undefined();
    let mut ticks = [undefined; Tick::ALL.len()];
    for (index, (operation, name)) in operations().into_iter().enumerate() {
        let function = c.host_function_named(operation.id(), name)?;
        ticks[index] = c.retain(function)?;
    }
    Ok(ticks)
}
