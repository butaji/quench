//! `fs` deprecation warnings: each code is emitted once, unless `--no-deprecation` silences it.

use super::*;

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
    let global = c.global_root()?;
    let process = get(c, global, "process")?;
    let silenced = get(c, process, "noDeprecation")?;
    if c.truthy_rooted(silenced)? {
        return Ok(());
    }
    let message = c.string_rooted(message);
    let kind = c.string_rooted("DeprecationWarning");
    let code = c.string_rooted(code);
    crate::modules::js::call_method(
        c,
        process,
        "emitWarning",
        &[message, kind, code, deprecated],
    )
    .map(drop)
}
