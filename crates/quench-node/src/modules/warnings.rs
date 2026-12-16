//! Warnings the host raises through `process.emitWarning`: the one spelling of that call.

use crate::modules::js::{Context, Done, Outcome, call_method, get, node_state, put};
use quench_runtime::{RootId, RootedError};

/// The `process` global, read through the global object.
pub(crate) fn global_process(c: &mut Context<'_>) -> Outcome {
    let global = c.global_root()?;
    get(c, global, "process")
}

/// `process.emitWarning(warning)` on the process module the node state holds.
pub(crate) fn emit(c: &mut Context<'_>, warning: RootId) -> Done {
    let process = node_state(c)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))?;
    let emit = get(c, process, "emitWarning")?;
    c.call_rooted(emit, process, &[warning])?;
    Ok(())
}

/// `process.emitWarning(message[, kind[, code[, ctor]]])` for a string message: each optional
/// argument is passed, by position, only when it is given.
pub(crate) fn emit_kind(
    c: &mut Context<'_>,
    process: RootId,
    message: &str,
    kind: Option<&str>,
    code: Option<&str>,
    ctor: Option<RootId>,
) -> Done {
    let mut values = vec![c.string_rooted(message)];
    values.extend(kind.map(|kind| c.string_rooted(kind)));
    values.extend(code.map(|code| c.string_rooted(code)));
    values.extend(ctor);
    call_method(c, process, "emitWarning", &values).map(drop)
}

/// A warning `Error` named `name` with `fields` set on it.
pub(crate) fn make(
    c: &mut Context<'_>,
    name: &str,
    message: &str,
    fields: &[(&str, RootId)],
) -> Outcome {
    let warning = c.error_rooted(message)?;
    let name = c.string_rooted(name);
    put(c, warning, "name", name)?;
    for &(field, value) in fields {
        put(c, warning, field, value)?;
    }
    Ok(warning)
}
