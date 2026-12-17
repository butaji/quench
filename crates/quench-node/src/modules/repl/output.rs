//! The REPL's writer: `repl.writer`, `util.inspect` with the writer's options, and the
//! coloured writer a server prints with when it uses colours.
use super::*;
use crate::modules::js::{call_method, get, set, Context};
use quench_runtime::{RootId, RootedError};
use crate::host::shared_vm::operation;

/// `repl.writer`: `util.inspect` with `writer.options` (Node's defaults plus `showProxy`).
pub(super) fn writer(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let writer = function(
        c,
        operation!("replWriter"),
        "writer",
        undefined,
    )?;
    let util = crate::host::shared_vm::commonjs::util_module(c)?;
    let inspect = get(c, util, "inspect")?;
    let defaults = get(c, inspect, "defaultOptions")?;
    let options = c.object_rooted()?;
    assign(c, options, defaults)?;
    let yes = c.boolean(true);
    set(c, options, "showProxy", yes)?;
    set(c, writer, "options", options)?;
    Ok(writer)
}

pub(crate) fn writer_call(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let module = module(c)?;
    let writer = get(c, module, "writer")?;
    let options = get(c, writer, "options")?;
    inspect(c, args.first().copied(), options)
}

fn inspect(
    c: &mut Context<'_>,
    value: Option<RootId>,
    options: RootId,
) -> Result<RootId, RootedError> {
    let value = value.unwrap_or_else(|| c.undefined());
    let util = crate::host::shared_vm::commonjs::util_module(c)?;
    call_method(c, util, "inspect", &[value, options])
}

/// A server's writer when it uses `repl.writer` with colours: the same options, coloured.
pub(crate) fn colored_writer(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let options = c.host_function_data()?;
    inspect(c, args.first().copied(), options)
}
