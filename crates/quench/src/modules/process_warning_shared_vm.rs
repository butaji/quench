//! Node's process warnings: `process.emitWarning` and the default `warning` listener
//! (`lib/internal/process/warning.js`'s semantics), in Rust.

use std::cell::Cell;
use std::io::Write;

use crate::modules::js::{get, is_undefined, node_state, Context};
use quench_runtime::{RootId, RootedError};

/// The name a warning takes without a `type`.
const DEFAULT_TYPE: &str = "Warning";
/// The runtime name a process reports when its release has none.
const DEFAULT_RUNTIME: &str = "node";
/// The positions of `emitWarning`'s `warning`, `type`, `code` and `ctor` arguments.
const WARNING_ARGUMENT: usize = 0;
const TYPE_ARGUMENT: usize = 1;
const CODE_ARGUMENT: usize = 2;
const CONSTRUCTOR_ARGUMENT: usize = 3;
/// The type whose warnings `--no-deprecation`, `--throw-deprecation` and
/// `--trace-deprecation` govern.
const DEPRECATION: &str = "DeprecationWarning";

thread_local! {
    /// Whether the "(Use `node --trace-warnings ...`)" hint has been printed.
    static TRACE_HINT_SHOWN: Cell<bool> = const { Cell::new(false) };
    /// The features `emit_experimental` has warned about.
    static EXPERIMENTAL_WARNED: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Node's `emitExperimentalWarning(feature)`: one `ExperimentalWarning` per feature.
pub(crate) fn emit_experimental(
    c: &mut Context<'_>,
    feature: &'static str,
) -> Result<(), RootedError> {
    let first = EXPERIMENTAL_WARNED.with_borrow_mut(|warned| {
        let first = !warned.contains(&feature);
        if first {
            warned.push(feature);
        }
        first
    });
    if first {
        let process = process(c)?;
        let emit = get(c, process, "emitWarning")?;
        let message = c.string_rooted(&format!(
            "{feature} is an experimental feature and might change at any time"
        ));
        let kind = c.string_rooted("ExperimentalWarning");
        c.call_rooted(emit, process, &[message, kind])?;
    }
    Ok(())
}

fn process(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    node_state(c)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))
}

/// Ahead of a warning that follows a release of the compiler's pages; nothing to build.
pub(crate) fn prepare(_: &mut Context<'_>) -> Result<(), RootedError> {
    Ok(())
}

/// `process.emitWarning`.
pub(crate) fn emit_warning(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    c.host_function_named(
        crate::host::shared_vm::operation!("processEmitWarning"),
        "emitWarning",
    )
}

/// The default `warning` listener.
pub(crate) fn on_warning(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    c.host_function_named(
        crate::host::shared_vm::operation!("processOnWarning"),
        "onWarning",
    )
}

fn validate_string(c: &mut Context<'_>, value: RootId, name: &str) -> Result<(), RootedError> {
    if c.string_text(value)?.is_none() {
        return Err(super::util_shared_vm::argument_type_error(
            c, value, name, "string",
        )?);
    }
    Ok(())
}

/// The arguments of `emitWarning` once its positional and options forms are read.
struct WarningArgs {
    warning: RootId,
    kind: RootId,
    code: RootId,
    constructor: RootId,
    detail: RootId,
}

/// `emitWarning(warning[, type[, code]][, ctor])` or `emitWarning(warning, options)`.
pub(crate) fn emit(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let parsed = warning_arguments(c, args, undefined)?;
    let warning = warning_object(c, &parsed)?;
    if deprecation_dropped(c, warning)? {
        return Ok(undefined);
    }
    let dispatch = c.host_function_with_data(
        crate::host::shared_vm::operation!("processEmitWarningEvent"),
        warning,
    )?;
    super::shared_event_loop::queue_next_tick(c, dispatch, undefined, &[])?;
    Ok(undefined)
}

fn warning_arguments(
    c: &mut Context<'_>,
    args: &[RootId],
    undefined: RootId,
) -> Result<WarningArgs, RootedError> {
    let argument = |index: usize| args.get(index).copied().unwrap_or(undefined);
    let mut parsed = WarningArgs {
        warning: argument(WARNING_ARGUMENT),
        kind: argument(TYPE_ARGUMENT),
        code: argument(CODE_ARGUMENT),
        constructor: argument(CONSTRUCTOR_ARGUMENT),
        detail: undefined,
    };
    read_type_or_options(c, &mut parsed, undefined)?;
    if !is_undefined(c, parsed.kind) {
        validate_string(c, parsed.kind, "type")?;
    }
    if c.is_callable_rooted(parsed.code)? {
        parsed.constructor = parsed.code;
        parsed.code = undefined;
    } else if !is_undefined(c, parsed.code) {
        validate_string(c, parsed.code, "code")?;
    }
    Ok(parsed)
}

/// The second argument as an options object, or as the constructor when it is callable.
fn read_type_or_options(
    c: &mut Context<'_>,
    parsed: &mut WarningArgs,
    undefined: RootId,
) -> Result<(), RootedError> {
    let kind = parsed.kind;
    if c.is_object_rooted(kind)? && !c.is_array_rooted(kind)? && !c.is_callable_rooted(kind)? {
        read_options(c, parsed)
    } else if c.is_callable_rooted(kind)? {
        parsed.constructor = kind;
        parsed.code = undefined;
        parsed.kind = c.string_rooted(DEFAULT_TYPE);
        Ok(())
    } else {
        Ok(())
    }
}

/// The `ctor`, `code`, `detail` and `type` properties of `emitWarning(warning, options)`.
fn read_options(c: &mut Context<'_>, parsed: &mut WarningArgs) -> Result<(), RootedError> {
    let options = parsed.kind;
    parsed.constructor = get(c, options, "ctor")?;
    parsed.code = get(c, options, "code")?;
    let given = get(c, options, "detail")?;
    if c.string_text(given)?.is_some() {
        parsed.detail = given;
    }
    parsed.kind = get(c, options, "type")?;
    if !c.truthy_rooted(parsed.kind)? {
        parsed.kind = c.string_rooted(DEFAULT_TYPE);
    }
    Ok(())
}

/// The warning `emitWarning` dispatches: a new `Error` for a message, or the error given.
fn warning_object(c: &mut Context<'_>, parsed: &WarningArgs) -> Result<RootId, RootedError> {
    if let Some(message) = c.string_text(parsed.warning)? {
        new_warning_error(c, &message, parsed)
    } else if !c.is_error_rooted(parsed.warning)? {
        Err(super::util_shared_vm::argument_type_error_with_expected(
            c,
            parsed.warning,
            "warning",
            "of type string or an instance of Error",
        )?)
    } else {
        Ok(parsed.warning)
    }
}

fn new_warning_error(
    c: &mut Context<'_>,
    message: &str,
    parsed: &WarningArgs,
) -> Result<RootId, RootedError> {
    let warning = c.error_rooted(message)?;
    let name = warning_name(c, parsed.kind)?;
    c.assign_named_property_rooted(warning, "name", name)?;
    for (key, value) in [("code", parsed.code), ("detail", parsed.detail)] {
        if !is_undefined(c, value) {
            c.assign_named_property_rooted(warning, key, value)?;
        }
    }
    capture_stack(c, warning, parsed.constructor)?;
    Ok(warning)
}

/// The `name` of a warning: its type, or `Warning` without one.
fn warning_name(c: &mut Context<'_>, kind: RootId) -> Result<RootId, RootedError> {
    let name = if c.truthy_rooted(kind)? {
        c.to_string(kind)?
    } else {
        DEFAULT_TYPE.to_owned()
    };
    Ok(c.string_rooted(&name))
}

/// `Error.captureStackTrace(warning, anchor)` when the global `Error` offers it.
fn capture_stack(
    c: &mut Context<'_>,
    warning: RootId,
    constructor: RootId,
) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let error = get(c, global, "Error")?;
    let capture = get(c, error, "captureStackTrace")?;
    if c.is_callable_rooted(capture)? {
        let anchor = capture_anchor(c, constructor)?;
        c.call_rooted(capture, error, &[warning, anchor])?;
    }
    Ok(())
}

/// The frame a captured stack starts below: the given constructor, else `process.emitWarning`.
fn capture_anchor(c: &mut Context<'_>, constructor: RootId) -> Result<RootId, RootedError> {
    if c.is_callable_rooted(constructor)? {
        return Ok(constructor);
    }
    let process = process(c)?;
    get(c, process, "emitWarning")
}

/// Whether `warning` is a deprecation (its `name` is `DeprecationWarning`).
fn is_deprecation(c: &mut Context<'_>, warning: RootId) -> Result<bool, RootedError> {
    let name = get(c, warning, "name")?;
    Ok(c.string_text(name)?.as_deref() == Some(DEPRECATION))
}

/// Whether `process.noDeprecation` is truthy.
fn no_deprecation_set(c: &mut Context<'_>, process: RootId) -> Result<bool, RootedError> {
    let silenced = get(c, process, "noDeprecation")?;
    c.truthy_rooted(silenced)
}

/// Whether `emitWarning` drops `warning`: a deprecation under `noDeprecation`, or throws it
/// under `throwDeprecation`.
fn deprecation_dropped(c: &mut Context<'_>, warning: RootId) -> Result<bool, RootedError> {
    let process = process(c)?;
    if !is_deprecation(c, warning)? {
        return Ok(false);
    }
    if no_deprecation_set(c, process)? {
        return Ok(true);
    }
    let throws = get(c, process, "throwDeprecation")?;
    if c.truthy_rooted(throws)? {
        return Err(c.throw(warning));
    }
    Ok(false)
}

/// `doEmitWarning(warning)`: `process.emit('warning', warning)`.
pub(crate) fn emit_event(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let warning = c.host_function_data()?;
    let process = process(c)?;
    let emit = get(c, process, "emit")?;
    let event = c.string_rooted("warning");
    c.call_rooted(emit, process, &[event, warning])
}

/// `onWarning(warning)`: prints an error warning unless it is a silenced deprecation.
pub(crate) fn on(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let warning = args.first().copied().unwrap_or(undefined);
    if c.is_error_rooted(warning)? {
        let process = process(c)?;
        print_warning(c, process, warning)?;
    }
    Ok(undefined)
}

/// Prints `(node:<pid>) [<code>] <stack or text>`, its detail and the trace hint, unless the
/// warning is a deprecation that `noDeprecation` silences.
fn print_warning(c: &mut Context<'_>, process: RootId, warning: RootId) -> Result<(), RootedError> {
    let deprecation = is_deprecation(c, warning)?;
    let silenced = no_deprecation_set(c, process)?;
    if deprecation && silenced {
        return Ok(());
    }
    let trace = trace_requested(c, process, deprecation)?;
    let mut message = warning_head(c, process, warning)?;
    message.push_str(&warning_body(c, warning, trace)?);
    append_trace_hint(c, process, deprecation, trace, &mut message)?;
    write_warning(c, &message);
    Ok(())
}

/// Whether the trace flags ask for stacks: `traceProcessWarnings`, or `traceDeprecation` for a
/// deprecation.
fn trace_requested(
    c: &mut Context<'_>,
    process: RootId,
    deprecation: bool,
) -> Result<bool, RootedError> {
    let trace_warnings = get(c, process, "traceProcessWarnings")?;
    let trace_deprecation = get(c, process, "traceDeprecation")?;
    Ok(c.truthy_rooted(trace_warnings)? || (deprecation && c.truthy_rooted(trace_deprecation)?))
}

/// `(<runtime>:<pid>) [<code>] `, the prefix of a printed warning.
fn warning_head(
    c: &mut Context<'_>,
    process: RootId,
    warning: RootId,
) -> Result<String, RootedError> {
    let runtime = runtime_name(c, process)?;
    let pid = get(c, process, "pid")?;
    let pid = c.to_string(pid)?;
    let mut message = format!("({runtime}:{pid}) ");
    let code = get(c, warning, "code")?;
    if c.truthy_rooted(code)? {
        message.push_str(&format!("[{}] ", c.to_string(code)?));
    }
    Ok(message)
}

/// The warning's stack when tracing and it has one, else its text, then its detail line.
fn warning_body(c: &mut Context<'_>, warning: RootId, trace: bool) -> Result<String, RootedError> {
    let stack = get(c, warning, "stack")?;
    let mut message = if trace && c.truthy_rooted(stack)? {
        c.to_string(stack)?
    } else {
        c.to_string(warning)?
    };
    let detail = get(c, warning, "detail")?;
    if let Some(detail) = c.string_text(detail)? {
        message.push('\n');
        message.push_str(&detail);
    }
    Ok(message)
}

/// `process.release.name`, or `node` when it is not set.
fn runtime_name(c: &mut Context<'_>, process: RootId) -> Result<String, RootedError> {
    let release = get(c, process, "release")?;
    let runtime = if c.is_object_rooted(release)? {
        get(c, release, "name")?
    } else {
        c.undefined()
    };
    if c.truthy_rooted(runtime)? {
        c.to_string(runtime)
    } else {
        Ok(DEFAULT_RUNTIME.to_owned())
    }
}

/// The one-time hint naming the trace flag, appended to the first warning that did not trace.
fn append_trace_hint(
    c: &mut Context<'_>,
    process: RootId,
    deprecation: bool,
    trace: bool,
    message: &mut String,
) -> Result<(), RootedError> {
    if trace || TRACE_HINT_SHOWN.get() {
        return Ok(());
    }
    TRACE_HINT_SHOWN.set(true);
    let flag = if deprecation {
        "--trace-deprecation"
    } else {
        "--trace-warnings"
    };
    let argv0 = get(c, process, "argv0")?;
    let argv0 = if c.truthy_rooted(argv0)? {
        c.to_string(argv0)?
    } else {
        DEFAULT_RUNTIME.to_owned()
    };
    message.push_str(&format!(
        "\n(Use `{} {flag} ...` to show where the warning was created)",
        basename(&argv0, ".exe")
    ));
    Ok(())
}

/// Writes a warning line to the `--redirect-warnings` file, or to stderr when there is none or
/// it cannot be written.
fn write_warning(c: &mut Context<'_>, message: &str) {
    let redirect = node_state(c)
        .borrow()
        .config
        .cli
        .string_value("--redirect-warnings")
        .map(str::to_owned);
    match redirect {
        Some(path) if !path.is_empty() => {
            let written = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .and_then(|mut file| writeln!(file, "{message}"));
            if written.is_err() {
                eprintln!("{message}");
            }
        }
        _ => eprintln!("{message}"),
    }
}

#[path = "process_warning_shared_vm/path_basename.rs"]
mod path_basename;
use path_basename::basename;
