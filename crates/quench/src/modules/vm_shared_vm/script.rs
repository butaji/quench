//! The `Script` class of `node:vm` over the binding's `ContextifyScript`: its constructor and
//! the `runInThisContext`, `runInContext` and `runInNewContext` methods.
use super::args::{
    is_undefined, kind, option, option_or, options_object, validate_buffer_source,
    validate_import_callback,
};
use super::context::new_context;
use crate::modules::contextify_shared_vm as contextify;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::{arg, get, methods, Context};
use crate::modules::util_shared_vm::{validate_boolean, validate_int32, validate_string};
use quench_runtime::{RootId, RootedError, ValueType};

const DEFAULT_FILENAME: &str = "evalmachine.<anonymous>";
/// `ContextifyScript.prototype.runInContext`'s timeout when none is given.
const NO_TIMEOUT: f64 = -1.0;

pub(super) fn script_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0builtin:vm-script", |c| {
        let base = contextify::script_class(c)?;
        let base_prototype = get(c, base, "prototype")?;
        let class =
            c.host_constructor_named(crate::host::shared_vm::operation!("vmScript"), "Script")?;
        c.set_prototype_rooted(class, base)?;
        let prototype = get(c, class, "prototype")?;
        c.set_prototype_rooted(prototype, base_prototype)?;
        // A class's prototype binding is fixed.
        let key = c.string_rooted("prototype");
        install_members(
            c,
            class,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::of(&[]),
            &[prototype],
        )?;
        methods(
            c,
            prototype,
            &[
                (
                    "runInThisContext",
                    crate::host::shared_vm::operation!("vmScriptRunInThisContext"),
                ),
                (
                    "runInContext",
                    crate::host::shared_vm::operation!("vmScriptRunInContext"),
                ),
                (
                    "runInNewContext",
                    crate::host::shared_vm::operation!("vmScriptRunInNewContext"),
                ),
            ],
        )?;
        Ok(class)
    })
}

/// The `options` a `Script` and the `run*` functions accept: a filename string stands for
/// `{ filename }`.
fn script_options(c: &mut Context<'_>, options: RootId) -> Result<Option<RootId>, RootedError> {
    if kind(c, options) == ValueType::String {
        let wrapped = c.object_rooted()?;
        c.assign_named_property_rooted(wrapped, "filename", options)?;
        return Ok(Some(wrapped));
    }
    options_object(c, options)
}

/// The code of `new Script(code)`: a string as it is, anything else converted.
fn script_code(c: &mut Context<'_>, code: RootId) -> Result<RootId, RootedError> {
    // ToString of a string is itself: its text, megabytes for a data script, is not copied.
    if c.string_utf8_length(code)?.is_some() {
        return Ok(code);
    }
    let text = c.to_string(code)?;
    Ok(c.decoded_string_rooted(&text))
}

/// The binding's arguments for `new Script`, its options read and validated.
fn script_binding_arguments(
    c: &mut Context<'_>,
    code: RootId,
    options: Option<RootId>,
) -> Result<[RootId; 7], RootedError> {
    let default_filename = c.string_rooted(DEFAULT_FILENAME);
    let filename = option_or(c, options, "filename", default_filename)?;
    let zero = c.number(0.0);
    let line = option_or(c, options, "lineOffset", zero)?;
    let column = option_or(c, options, "columnOffset", zero)?;
    let cached = option(c, options, "cachedData")?;
    let no = c.boolean(false);
    let produce = option_or(c, options, "produceCachedData", no)?;
    let import = option(c, options, "importModuleDynamically")?;
    validate_string(c, filename, "options.filename")?;
    validate_int32(c, line, "options.lineOffset")?;
    validate_int32(c, column, "options.columnOffset")?;
    if !is_undefined(c, cached) {
        validate_buffer_source(c, cached, "options.cachedData")?;
    }
    validate_boolean(c, produce, "options.produceCachedData")?;
    validate_import_callback(c, import, "options.importModuleDynamically")?;
    let undefined = c.undefined();
    Ok([code, filename, line, column, cached, produce, undefined])
}

/// `new Script(code, options)`.
pub(crate) fn script(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::require_new(c, "Script", None)?;
    let code = arg(c, args, 0);
    let code = script_code(c, code)?;
    let options = arg(c, args, 1);
    let options = script_options(c, options)?;
    let binding = script_binding_arguments(c, code, options)?;
    contextify::script(c, receiver, &binding)
}

/// `getRunInContextArgs(contextifiedObject, options)`: the binding's arguments.
fn run_arguments(
    c: &mut Context<'_>,
    context: RootId,
    options: RootId,
) -> Result<[RootId; 5], RootedError> {
    let options = options_object(c, options)?;
    let timeout = option(c, options, "timeout")?;
    let timeout = if is_undefined(c, timeout) {
        c.number(NO_TIMEOUT)
    } else {
        let maximum = c.number(f64::from(u32::MAX));
        crate::modules::util_shared_vm::validate_integer(
            c,
            timeout,
            "options.timeout",
            1.0,
            maximum,
        )?;
        timeout
    };
    let yes = c.boolean(true);
    let no = c.boolean(false);
    let display_errors = option_or(c, options, "displayErrors", yes)?;
    let break_on_sigint = option_or(c, options, "breakOnSigint", no)?;
    validate_boolean(c, display_errors, "options.displayErrors")?;
    validate_boolean(c, break_on_sigint, "options.breakOnSigint")?;
    Ok([context, timeout, display_errors, break_on_sigint, no])
}

/// `script.runInThisContext(options)`.
pub(crate) fn script_run_in_this_context(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let options = arg(c, args, 0);
    let null = c.null();
    let arguments = run_arguments(c, null, options)?;
    contextify::run_in_context(c, receiver, &arguments)
}

/// `script.runInContext(contextifiedObject, options)`.
pub(crate) fn script_run_in_context(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let context = arg(c, args, 0);
    let options = arg(c, args, 1);
    contextify::context_record(c, context)?;
    let arguments = run_arguments(c, context, options)?;
    contextify::run_in_context(c, receiver, &arguments)
}

/// `script.runInNewContext(contextObject, options)`.
pub(crate) fn script_run_in_new_context(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let sandbox = arg(c, args, 0);
    let options = arg(c, args, 1);
    let context = new_context(c, sandbox, options)?;
    script_run_in_context(c, receiver, &[context, options])
}
