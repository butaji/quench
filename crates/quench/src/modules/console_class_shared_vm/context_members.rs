//! The inspector console context: a console whose methods are all no-ops.

use crate::modules::event_target_shared_vm::{Attrs, Member, MethodData, install_members};
use crate::modules::js::Context;
use quench_runtime::{RootId, RootedError};

/// The members of an inspector console context, which write only to an inspector session. Each is
/// a no-op named after its key.
const CONTEXT_MEMBERS: [Member; 22] = [
    Member::method(
        "dir",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "dirXml",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "table",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "groupEnd",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "clear",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "count",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "countReset",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "profile",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "profileEnd",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "timeLog",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "debug",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "error",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "info",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "log",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "warn",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "trace",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "group",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "groupCollapsed",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "assert",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "time",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "timeEnd",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
    Member::method(
        "timeStamp",
        crate::host::shared_vm::marked_operation!("consoleNoop"),
        MethodData::Plain,
    ),
];

/// `console.context(name)`: a console of no-op methods.
pub(crate) fn context(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let context = c.object_rooted()?;
    install_members(c, context, &CONTEXT_MEMBERS, Attrs::ENUMERABLE, &[])?;
    Ok(context)
}

