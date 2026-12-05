//! Contexts as realms: a context's record, its console, and the code generation a context
//! may forbid.
use super::*;

/// The record of the context `sandbox` stands for, or ERR_INVALID_ARG_TYPE.
pub(crate) fn context_record(c: &mut Context<'_>, sandbox: RootId) -> Result<RootId, RootedError> {
    match find_record(c, sandbox)? {
        Some(record) => Ok(record),
        None => Err(
            super::super::util_shared_vm::argument_type_error_with_expected(
                c,
                sandbox,
                "contextifiedObject",
                "an vm.Context",
            )?,
        ),
    }
}

pub(crate) fn find_record(
    c: &mut Context<'_>,
    sandbox: RootId,
) -> Result<Option<RootId>, RootedError> {
    if !c.is_object_rooted(sandbox)? {
        return Ok(None);
    }
    let key = slot_key(c, slot::CONTEXT)?;
    let record = c.get_property_rooted(sandbox, key)?;
    Ok(defined(c, record).then_some(record))
}

/// `isContext(object)`.
pub(crate) fn is_context(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let object = arg(c, args, 0);
    let found = find_record(c, object)?.is_some();
    Ok(c.boolean(found))
}

/// V8's console methods, in its order. A context's console reports to the inspector, which
/// Quench has none of, so each does nothing.
const CONSOLE_METHODS: [&str; 24] = [
    "debug",
    "error",
    "info",
    "log",
    "warn",
    "dir",
    "dirxml",
    "table",
    "trace",
    "group",
    "groupCollapsed",
    "groupEnd",
    "clear",
    "count",
    "countReset",
    "assert",
    "profile",
    "profileEnd",
    "time",
    "timeLog",
    "timeEnd",
    "timeStamp",
    "context",
    "createTask",
];

pub(super) fn install_console(c: &mut Context<'_>, global: RootId) -> Result<(), RootedError> {
    let object = get(c, global, "Object")?;
    let console = c.construct_rooted(object, object, &[])?;
    for name in CONSOLE_METHODS {
        let method = c.host_function_named(
            crate::host::shared_vm::operation!("contextifyConsoleMethod"),
            name,
        )?;
        c.assign_named_property_rooted(console, name, method)?;
    }
    let symbol = get(c, global, "Symbol")?;
    let tag = get(c, symbol, "toStringTag")?;
    let name = c.string_rooted("console");
    c.define_data_property_rooted(console, tag, name, false, false, true)?;
    let key = c.string_rooted("console");
    c.define_data_property_rooted(global, key, console, true, false, true)?;
    Ok(())
}

pub(crate) fn console_method(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(c.undefined())
}

/// `codeGeneration: { strings: false }`: the realm's `eval` and `Function` throw its EvalError.
pub(super) fn disallow_code_generation(
    c: &mut Context<'_>,
    global: RootId,
) -> Result<(), RootedError> {
    let eval_error = get(c, global, "EvalError")?;
    let operation = crate::host::shared_vm::operation!("contextifyRejectCodeGeneration");
    let eval = c.host_function_named_with_data(operation, "eval", eval_error)?;
    let function = c.host_constructor_named_with_data(operation, "Function", eval_error)?;
    for (name, reject) in [("eval", eval), ("Function", function)] {
        let key = c.string_rooted(name);
        c.define_data_property_rooted(global, key, reject, true, false, true)?;
    }
    Ok(())
}

pub(crate) fn reject_code_generation(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    const MESSAGE: &str = "Code generation from strings disallowed for this context";
    let eval_error = c.host_function_data()?;
    let message = c.string_rooted(MESSAGE);
    let error = c.construct_rooted(eval_error, eval_error, &[message])?;
    Err(c.throw(error))
}
