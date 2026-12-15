//! `fs` deprecation warnings: each code is emitted once, unless `--no-deprecation` silences it.

use super::*;
use crate::modules::warnings;

/// `process.emitWarning(message, 'DeprecationWarning', code, deprecated)` the first time
/// `code` is deprecated, unless `--no-deprecation` silences it.
pub(crate) fn emit_deprecation(
    c: &mut Context<'_>,
    message: &str,
    code: &str,
    deprecated: RootId,
) -> Result<(), RootedError> {
    let shared = node_state(c);
    if shared
        .borrow()
        .modules
        .fs_classes
        .deprecations
        .iter()
        .any(|warned| warned == code)
    {
        return Ok(());
    }
    shared
        .borrow_mut()
        .modules
        .fs_classes
        .deprecations
        .push(code.to_owned());
    emit_warning(c, message, code, deprecated)
}

/// Emits the `DeprecationWarning` through `process.emitWarning`, unless `process.noDeprecation` is set.
fn emit_warning(
    c: &mut Context<'_>,
    message: &str,
    code: &str,
    deprecated: RootId,
) -> Result<(), RootedError> {
    let process = warnings::global_process(c)?;
    let silenced = get(c, process, "noDeprecation")?;
    if c.truthy_rooted(silenced)? {
        return Ok(());
    }
    warnings::emit_kind(
        c,
        process,
        message,
        Some("DeprecationWarning"),
        Some(code),
        Some(deprecated),
    )
}
