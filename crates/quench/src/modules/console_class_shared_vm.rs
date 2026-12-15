//! The `Console` class (`lib/internal/console/constructor.js`) and the global console's
//! members beyond its writers.
//!
//! A console's state is one private slot: its group indentation, counters and timers. Its
//! streams are its `_stdout` and `_stderr`; the global console writes to the process's.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, FunctionName, Key, Member, MethodData, install_members};
use crate::modules::host_members::define_data;
use super::console_shared_vm::Stream;
use crate::modules::js::{Context, arg, get, node_state, put};
use quench_runtime::{RootId, RootedError};

#[path = "console_class_shared_vm/methods.rs"]
mod methods;
use methods::{Method, PROTOTYPE_KEYS, run};

/// The cache key of the private symbol naming a console's slot.
const SLOT_KEY: &str = "\0node/console/slot";
/// The slot's fields.
const INDENT: &str = "indent";
const INDENT_WIDTH: &str = "indentWidth";
const COUNTS: &str = "counts";
const TIMERS: &str = "timers";
const IGNORE_ERRORS: &str = "ignoreErrors";
/// `kMaxGroupIndentation`, and the default group indentation.
const MAX_GROUP_INDENTATION: f64 = 1000.0;
const DEFAULT_GROUP_INDENTATION: f64 = 2.0;
/// The positions of `new Console(stdout, stderr, ignoreErrors)`'s arguments.
const STDERR_ARGUMENT: usize = 1;
const IGNORE_ERRORS_ARGUMENT: usize = 2;

fn slot_key(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let shared = node_state(c);
    if let Some(key) = shared.borrow().apis.builtin_cache.get(SLOT_KEY).copied() {
        return Ok(key);
    }
    let key = c.private_symbol_rooted(Some("kConsoleState"));
    let retained = c.retain(key)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(SLOT_KEY.into(), retained);
    Ok(key)
}

/// Gives `console` a fresh state.
fn attach_state(
    c: &mut Context<'_>,
    console: RootId,
    ignore_errors: bool,
    indent_width: f64,
) -> Result<RootId, RootedError> {
    let state = c.null_object_rooted()?;
    let empty = c.string_rooted("");
    put(c, state, INDENT, empty)?;
    let width = c.number(indent_width);
    put(c, state, INDENT_WIDTH, width)?;
    for name in [COUNTS, TIMERS] {
        let table = c.null_object_rooted()?;
        put(c, state, name, table)?;
    }
    let ignore = c.boolean(ignore_errors);
    put(c, state, IGNORE_ERRORS, ignore)?;
    let key = slot_key(c)?;
    define_data(c, console, &[(Key::Rooted(key), state)], Attrs::HIDDEN)?;
    Ok(state)
}

/// `console`'s state; the global console's is made on first use.
fn state(c: &mut Context<'_>, console: RootId) -> Result<RootId, RootedError> {
    let key = slot_key(c)?;
    if c.is_object_rooted(console)? {
        if let Some(state) = c
            .own_property_fields_rooted(console, key)?
            .and_then(|fields| fields.value)
        {
            return Ok(state);
        }
    }
    let global = super::console_shared_vm::facade(c)?;
    if c.strict_equal_rooted(console, global)? {
        return attach_state(c, console, true, DEFAULT_GROUP_INDENTATION);
    }
    let error = c.type_error_rooted("Illegal invocation")?;
    Err(c.throw(error))
}

/// The group indentation `console` writes lines with.
pub(super) fn indentation(c: &mut Context<'_>, console: RootId) -> Result<String, RootedError> {
    let state = state(c, console)?;
    let indent = get(c, state, INDENT)?;
    c.to_string(indent)
}

/// `kWriteToConsole`: `text` indented by the group indentation, written with a newline to
/// the console's stream; write errors are ignored unless the console was told otherwise.
pub(super) fn write_text(
    c: &mut Context<'_>,
    console: RootId,
    stream: Stream,
    text: &str,
) -> Result<RootId, RootedError> {
    let line = console_line(c, console, text)?;
    let global = super::console_shared_vm::facade(c)?;
    if c.strict_equal_rooted(console, global)? {
        return super::console_shared_vm::write_stream(c, stream, &line);
    }
    let target = get(
        c,
        console,
        if matches!(stream, Stream::Stdout) {
            "_stdout"
        } else {
            "_stderr"
        },
    )?;
    let text = c.string_rooted(&line);
    let state = state(c, console)?;
    let ignore = get(c, state, IGNORE_ERRORS)?;
    if !c.truthy_rooted(ignore)? {
        let write = get(c, target, "write")?;
        return c.call_rooted(write, target, &[text]);
    }
    guarded_stream_write(c, target, text)
}

/// `text` indented by the console's group indentation, with its newline.
fn console_line(c: &mut Context<'_>, console: RootId, text: &str) -> Result<String, RootedError> {
    let indent = indentation(c, console)?;
    let mut line = if indent.is_empty() {
        text.to_owned()
    } else {
        format!("{indent}{}", text.replace('\n', &format!("\n{indent}")))
    };
    line.push('\n');
    Ok(line)
}

/// A write to a console's stream that has no `error` listener of its own: `text` is written
/// under a no-op `error` guard, which is removed again.
fn guarded_stream_write(
    c: &mut Context<'_>,
    target: RootId,
    text: RootId,
) -> Result<RootId, RootedError> {
    // Node guards the write with a no-op `error` listener while the stream has none, and
    // ignores what the write throws; removing the guard can still throw.
    let noop = c.host_function_named(crate::host::shared_vm::operation!("consoleNoop"), "noop")?;
    let error_event = c.string_rooted("error");
    let _ = guarded_write(c, target, text, noop, error_event);
    let remove = get(c, target, "removeListener")?;
    c.call_rooted(remove, target, &[error_event, noop])?;
    Ok(c.undefined())
}

fn guarded_write(
    c: &mut Context<'_>,
    target: RootId,
    text: RootId,
    noop: RootId,
    error_event: RootId,
) -> Result<(), RootedError> {
    let count = get(c, target, "listenerCount")?;
    let count = c.call_rooted(count, target, &[error_event])?;
    if c.to_number(count)? == 0.0 {
        let once = get(c, target, "once")?;
        c.call_rooted(once, target, &[error_event, noop])?;
    }
    let write = get(c, target, "write")?;
    c.call_rooted(write, target, &[text])?;
    Ok(())
}

/// The console a method acts on: its bound console, else its receiver.
fn console_of(c: &mut Context<'_>, receiver: RootId) -> Result<(Method, RootId), RootedError> {
    let data = c.host_function_data()?;
    let code = get(c, data, "method")?;
    let method = Method::ALL[c.to_number(code)? as usize];
    let bound = get(c, data, "console")?;
    let console = if c
        .rooted_value(bound)
        .is_some_and(|value| value.is_undefined())
    {
        receiver
    } else {
        bound
    };
    Ok((method, console))
}

/// The data of a console method's function: its method's code, and the console it acts on when
/// it is bound to one.
fn method_data(
    c: &mut Context<'_>,
    method: Method,
    console: Option<RootId>,
) -> Result<RootId, RootedError> {
    let data = c.null_object_rooted()?;
    let code = c.number(method.code());
    put(c, data, "method", code)?;
    if let Some(console) = console {
        put(c, data, "console", console)?;
    }
    Ok(data)
}

/// A method's host function, bound to `console` when given.
fn method_function(
    c: &mut Context<'_>,
    name: &str,
    method: Method,
    console: Option<RootId>,
) -> Result<RootId, RootedError> {
    let data = method_data(c, method, console)?;
    c.host_function_named_with_data(
        crate::host::shared_vm::operation!("consoleMethod"),
        name,
        data,
    )
}

/// `Console.prototype`'s methods: each keyed by its key, named by its name, with its length. The
/// method's data is the capture at its position in `PROTOTYPE_KEYS`.
fn prototype_members() -> Vec<Member> {
    PROTOTYPE_KEYS
        .iter()
        .enumerate()
        .map(|(slot, &(key, name, _, length))| {
            Member::Method(
                crate::modules::event_target_shared_vm::Method::keyed(
                    Key::Name(key),
                    crate::host::shared_vm::marked_operation!("consoleMethod"),
                    MethodData::Capture(slot),
                )
                .with_function_name(FunctionName::Exact(name))
                .with_length(length),
            )
        })
        .collect()
}

/// A console's methods bound to it, each keyed and named by its name, as `new Console` keeps
/// them. Each method's data is the capture at its position in `PROTOTYPE_KEYS`.
fn bound_members() -> Vec<Member> {
    PROTOTYPE_KEYS
        .iter()
        .enumerate()
        .map(|(slot, &(_, name, _, _))| {
            Member::Method(crate::modules::event_target_shared_vm::Method::named(
                name,
                crate::host::shared_vm::marked_operation!("consoleMethod"),
                MethodData::Capture(slot),
            ))
        })
        .collect()
}

/// Every console method: the bound console's, else the receiver's.
pub(crate) fn invoke(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (method, console) = console_of(c, receiver)?;
    run(c, console, method, args)
}

/// Defines `console`'s members after its writers: the methods bound to it, the streams,
/// the error handlers and `Console`, in `CONSOLE_KEYS` order.
pub(super) fn install_global_members(
    c: &mut Context<'_>,
    console: RootId,
    keys: &[(&str, bool)],
) -> Result<(), RootedError> {
    let process = node_state(c)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))?;
    for &(key, enumerable) in keys {
        let value = global_member(c, process, console, key)?;
        let key = c.string_rooted(key);
        let attrs = if enumerable { Attrs::ENUMERABLE } else { Attrs::HIDDEN };
        define_data(c, console, &[(Key::Rooted(key), value)], attrs)?;
    }
    Ok(())
}

/// The value of the global console's member `key`: a stream, an error handler, the `_times`
/// map, the `Console` class, or a method bound to `console`.
fn global_member(
    c: &mut Context<'_>,
    process: RootId,
    console: RootId,
    key: &str,
) -> Result<RootId, RootedError> {
    match key {
        "_stdout" => get(c, process, "stdout"),
        "_stderr" => get(c, process, "stderr"),
        "_stdoutErrorHandler" | "_stderrErrorHandler" => noop_named(c, ""),
        "_ignoreErrors" => Ok(c.boolean(true)),
        "_times" => new_map(c),
        "Console" => class(c),
        "profile" | "profileEnd" | "timeStamp" => noop_named(c, key),
        "context" => {
            c.host_function_named(crate::host::shared_vm::operation!("consoleContext"), key)
        }
        "createTask" => {
            c.host_function_named(crate::host::shared_vm::operation!("consoleCreateTask"), key)
        }
        name => method_function(c, name, prototype_method(name)?, Some(console)),
    }
}

/// The `Console.prototype` method that the member `name` installs.
fn prototype_method(name: &str) -> Result<Method, RootedError> {
    PROTOTYPE_KEYS
        .iter()
        .find(|(candidate, _, _, _)| *candidate == name)
        .map(|&(_, _, method, _)| method)
        .ok_or_else(|| RootedError::host(format!("unknown console member {name}")))
}

/// A new `Map`, the `_times` member of a console.
fn new_map(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let global = c.global_root()?;
    let map = get(c, global, "Map")?;
    c.construct_rooted(map, map, &[])
}

/// A function that does nothing: a stream write's error handler, and the inspector's console
/// methods without an inspector session.
pub(crate) fn noop(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    Ok(c.undefined())
}

fn noop_named(c: &mut Context<'_>, name: &str) -> Result<RootId, RootedError> {
    c.host_function_named(crate::host::shared_vm::operation!("consoleNoop"), name)
}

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

/// `console.createTask(name)`'s task: its `run`, which calls its argument.
const TASK_MEMBERS: [Member; 1] = [Member::method(
    "run",
    crate::host::shared_vm::marked_operation!("consoleTaskRun"),
    MethodData::Plain,
)];

/// `console.createTask(name)`: a task whose `run(fn)` calls `fn`.
pub(crate) fn create_task(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let task = c.object_rooted()?;
    install_members(c, task, &TASK_MEMBERS, Attrs::ENUMERABLE, &[])?;
    Ok(task)
}

pub(crate) fn task_run(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let function = arg(c, args, 0);
    let undefined = c.undefined();
    c.call_rooted(function, undefined, &[])
}

/// The `Console` class, built once.
pub(crate) fn class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    const CLASS_KEY: &str = "\0node/console/class";
    let shared = node_state(c);
    if let Some(class) = shared.borrow().apis.builtin_cache.get(CLASS_KEY).copied() {
        return Ok(class);
    }
    let class = c.host_constructor_named(
        crate::host::shared_vm::operation!("consoleConstructor"),
        "Console",
    )?;
    let prototype = get(c, class, "prototype")?;
    let mut captures = Vec::with_capacity(PROTOTYPE_KEYS.len());
    for &(_, _, method, _) in &PROTOTYPE_KEYS {
        captures.push(method_data(c, method, None)?);
    }
    install_members(c, prototype, &prototype_members(), Attrs::ENUMERABLE, &captures)?;
    let retained = c.retain(class)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(CLASS_KEY.into(), retained);
    Ok(class)
}

fn writable(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    if !c.is_object_rooted(stream)? {
        return Ok(false);
    }
    let write = get(c, stream, "write")?;
    c.is_callable_rooted(write)
}

fn writable_stream_error(c: &mut Context<'_>, name: &str) -> RootedError {
    match c.type_error_rooted(&format!(
        "Console expects a writable stream instance for {name}"
    )) {
        Ok(error) => match super::node_errors_shared_vm::decorate_type_error(
            c,
            error,
            crate::modules::codes::CONSOLE_WRITABLE_STREAM,
        ) {
            Ok(()) => c.throw(error),
            Err(error) => error,
        },
        Err(error) => error,
    }
}

/// `new Console(stdout, stderr, ignoreErrors)` or `new Console({ stdout, stderr,
/// ignoreErrors, groupIndentation })`; without `new`, constructs.
pub(crate) fn constructor(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if c.new_target_rooted().is_none() {
        let class = class(c)?;
        return c.construct_rooted(class, class, args);
    }
    let options = arg(c, args, 0);
    let by_position = !c.truthy_rooted(options)? || writable(c, options)?;
    let (stdout, stderr, ignore, indentation) = constructor_streams(c, args, options, by_position)?;
    if !writable(c, stdout)? {
        return Err(writable_stream_error(c, "stdout"));
    }
    if !writable(c, stderr)? {
        return Err(writable_stream_error(c, "stderr"));
    }
    let indentation = group_indentation(c, indentation)?;
    let ignore_errors = c
        .rooted_value(ignore)
        .is_none_or(|value| value.is_undefined())
        || c.truthy_rooted(ignore)?;
    let ignore = c.boolean(ignore_errors);
    let times = new_map(c)?;
    install_instance_members(c, receiver, [stdout, stderr, ignore, times])?;
    attach_state(c, receiver, ignore_errors, indentation)?;
    Ok(c.undefined())
}

/// The streams, error flag and group indentation `new Console` was given, by position or in an
/// options object; `stderr` defaults to `stdout`.
fn constructor_streams(
    c: &mut Context<'_>,
    args: &[RootId],
    options: RootId,
    by_position: bool,
) -> Result<(RootId, RootId, RootId, RootId), RootedError> {
    let (stdout, stderr, ignore, indentation) = if by_position {
        (
            options,
            arg(c, args, STDERR_ARGUMENT),
            arg(c, args, IGNORE_ERRORS_ARGUMENT),
            c.undefined(),
        )
    } else {
        let stdout = get(c, options, "stdout")?;
        let stderr = get(c, options, "stderr")?;
        let ignore = get(c, options, "ignoreErrors")?;
        let indentation = get(c, options, "groupIndentation")?;
        (stdout, stderr, ignore, indentation)
    };
    let stderr = if c
        .rooted_value(stderr)
        .is_some_and(|value| value.is_undefined())
    {
        stdout
    } else {
        stderr
    };
    Ok((stdout, stderr, ignore, indentation))
}

/// The group indentation `new Console` takes: the default when undefined, else an integer up to
/// `MAX_GROUP_INDENTATION`.
fn group_indentation(c: &mut Context<'_>, indentation: RootId) -> Result<f64, RootedError> {
    if c.rooted_value(indentation)
        .is_some_and(|value| value.is_undefined())
    {
        return Ok(DEFAULT_GROUP_INDENTATION);
    }
    let maximum = c.number(MAX_GROUP_INDENTATION);
    super::util_shared_vm::validate_integer(c, indentation, "groupIndentation", 0.0, maximum)
}

/// A `new Console`'s own members: its methods bound to it, then its streams, their error
/// handlers, `_ignoreErrors` and `_times`. `values` are the stdout, stderr, the error-ignoring
/// flag and the `_times` map, in that order.
fn install_instance_members(
    c: &mut Context<'_>,
    receiver: RootId,
    values: [RootId; 4],
) -> Result<(), RootedError> {
    let mut captures = Vec::with_capacity(PROTOTYPE_KEYS.len());
    for &(_, _, method, _) in &PROTOTYPE_KEYS {
        captures.push(method_data(c, method, Some(receiver))?);
    }
    install_members(c, receiver, &bound_members(), Attrs::ENUMERABLE, &captures)?;
    let members = [
        Member::Data(Key::Name("_stdout"), DataValue::Capture(0)),
        Member::Data(Key::Name("_stderr"), DataValue::Capture(1)),
        Member::Method(
            crate::modules::event_target_shared_vm::Method::named(
                "_stdoutErrorHandler",
                crate::host::shared_vm::marked_operation!("consoleNoop"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            crate::modules::event_target_shared_vm::Method::named(
                "_stderrErrorHandler",
                crate::host::shared_vm::marked_operation!("consoleNoop"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Data(Key::Name("_ignoreErrors"), DataValue::Capture(2)),
        Member::Data(Key::Name("_times"), DataValue::Capture(3)),
    ];
    install_members(c, receiver, &members, Attrs::HIDDEN, &values)
}
