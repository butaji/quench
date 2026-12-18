//! The global `console`: the object Node's `internal/console/global.js` makes, with the same
//! prototype shape, Node's own keys in its order (`CONSOLE_KEYS`), and `Symbol.toStringTag`.
//! Every key but the writing methods (`WRITERS`) is a lazy member the Rust console
//! (`console_class_shared_vm`) defines on first use. A writer writes a call of plain strings
//! and primitives directly (`plain_line`), and formats any other (`console_format_shared_vm`).

use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use quench_runtime::{NativeContext, RootId, RootedError};
use crate::host::shared_vm::operation;

/// The global console (`facade`).
const CONSOLE: &str = "\0node/console/global";

use crate::modules::keys::STDERR;
use crate::modules::process_shared_vm::{STDERR_FD, STDOUT_FD, deliver_stream_bytes};
use crate::modules::tty_state::is_terminal_fd;
use crate::{modules::js::{memo, node_state}, modules::keys::STDOUT};
/// Set once `internal/util/inspect.js` has loaded: from then on its options
/// (`inspect.defaultOptions`) may differ from Node's defaults, so `log` leaves every
/// non-string argument to the SDK.
const INSPECT_LOADED: &str = "\0node/console/inspect-loaded";
const WRITE_NAME: &str = "\0node/console/write-name";
/// The variable that makes Node's console colorize output that is not a terminal
/// (`internal/util/colors.js` `shouldColorize`).
const FORCE_COLOR: &str = "FORCE_COLOR";

/// The own string keys of the SDK's global console after Node's bootstrap, in order, with
/// whether each is enumerable. The writers (`WRITERS`) come first and stay the global
/// console's own.
const CONSOLE_KEYS: [(&str, bool); 31] = [
    ("log", true),
    ("info", true),
    ("debug", true),
    ("warn", true),
    ("error", true),
    ("dir", true),
    ("time", true),
    ("timeEnd", true),
    ("timeLog", true),
    ("trace", true),
    ("assert", true),
    ("clear", true),
    ("count", true),
    ("countReset", true),
    ("group", true),
    ("groupEnd", true),
    ("table", true),
    ("dirxml", true),
    ("groupCollapsed", true),
    ("_stdoutErrorHandler", false),
    ("_stderrErrorHandler", false),
    ("_ignoreErrors", false),
    ("_times", false),
    ("Console", true),
    ("profile", true),
    ("profileEnd", true),
    ("timeStamp", true),
    ("context", true),
    ("createTask", true),
    ("_stdout", false),
    ("_stderr", false),
];

/// The stream a writing method writes to: the process property and its cache key.
#[derive(Clone, Copy)]
pub(super) enum Stream {
    Stdout,
    Stderr,
}

impl Stream {
    fn property(self) -> &'static str {
        match self {
            Stream::Stdout => "stdout",
            Stream::Stderr => "stderr",
        }
    }

    fn cache_key(self) -> &'static str {
        match self {
            Stream::Stdout => STDOUT,
            Stream::Stderr => STDERR,
        }
    }

    fn descriptor(self) -> i32 {
        match self {
            Stream::Stdout => STDOUT_FD,
            Stream::Stderr => STDERR_FD,
        }
    }
}

/// The SDK console's writing methods (`consoleMethods` in `internal/console/constructor.js`),
/// the first `CONSOLE_KEYS` in order: `log`, `info` and `debug` format for stdout, `warn` and
/// `error` for stderr.
const WRITERS: [Stream; 5] = [
    Stream::Stdout,
    Stream::Stdout,
    Stream::Stdout,
    Stream::Stderr,
    Stream::Stderr,
];

/// The `%` that starts a format specifier in the SDK's `formatWithOptions`.
const FORMAT_SPECIFIER: char = '%';

fn cached(context: &mut NativeContext<'_>, name: &str) -> Option<RootId> {
    node_state(context)
        .borrow()
        .apis
        .builtin_cache
        .get(name)
        .copied()
}

fn cache(context: &mut NativeContext<'_>, name: &str, value: RootId) -> Result<(), RootedError> {
    let value = context.retain(value)?;
    node_state(context)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(name.into(), value);
    Ok(())
}

/// The global console, made on first use.
pub(crate) fn facade(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    memo(context, CONSOLE, build_facade)
}

fn build_facade(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    // `{ __proto__: {} }`, as `internal/console/global.js` makes it.
    let console = context.object_rooted()?;
    let prototype = context.object_rooted()?;
    context.set_prototype_rooted(console, prototype)?;
    // `log` is the writer every program calls, so it is bound now; the other writers are
    // bound on their first read (`initialize_writer`), each at its place in `CONSOLE_KEYS`.
    let write = context.host_function(operation!("consoleWrite"))?;
    bind_writer(context, console, write, 0)?;
    let writer = context.host_function(operation!("consoleWriterInitialize"))?;
    let lazy_writers: Vec<&str> = CONSOLE_KEYS[1..WRITERS.len()]
        .iter()
        .map(|&(name, _)| name)
        .collect();
    context.define_lazy_members_each_rooted(console, &lazy_writers, true, writer)?;
    context.release_root(writer);
    let initializer = context.host_function(operation!("consoleLoad"))?;
    context.define_lazy_holder_keys_rooted(console, &CONSOLE_KEYS[WRITERS.len()..], initializer)?;
    let global = context.global_root()?;
    let symbol = lookup_property(context, global, "Symbol")?;
    let tag = lookup_property(context, symbol, "toStringTag")?;
    let tag_value = context.string_rooted("console");
    define_data(context, console, &[(Key::Rooted(tag), tag_value)], Attrs::CONFIGURABLE)?;
    Ok(console)
}

/// Defines the writer at `index` of `WRITERS` on the console, bound to the console and to that
/// index, as the SDK binds every method of its global console.
fn bind_writer(
    context: &mut NativeContext<'_>,
    console: RootId,
    write: RootId,
    index: usize,
) -> Result<(), RootedError> {
    let (writer_key, enumerable) = CONSOLE_KEYS[index];
    let global = context.global_root()?;
    let function = lookup_property(context, global, "Function")?;
    let function_prototype = lookup_property(context, function, "prototype")?;
    let bind = lookup_property(context, function_prototype, "bind")?;
    let name = context.string_rooted("name");
    let length = context.string_rooted("length");
    let variadic = context.number(0.0);
    let index = context.number(index as f64);
    let method = context.call_rooted(bind, write, &[console, index])?;
    let key = context.string_rooted(writer_key);
    let attrs = if enumerable { Attrs::ENUMERABLE } else { Attrs::HIDDEN };
    define_data(context, console, &[(Key::Rooted(key), method)], attrs)?;
    define_data(context, method, &[(Key::Rooted(name), key)], Attrs::CONFIGURABLE)?;
    define_data(context, method, &[(Key::Rooted(length), variadic)], Attrs::CONFIGURABLE)
}

/// The initializer of a lazy writer: `args` are the console and the writer's name, which
/// `WRITERS` gives its index.
pub(crate) fn initialize_writer(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let console = *args
        .first()
        .ok_or_else(|| RootedError::host("console writer initializer has no console"))?;
    let key = *args
        .get(1)
        .ok_or_else(|| RootedError::host("console writer initializer has no name"))?;
    let name = context.to_string(key)?;
    let index = CONSOLE_KEYS[..WRITERS.len()]
        .iter()
        .position(|&(writer, _)| writer == name)
        .ok_or_else(|| RootedError::host("console writer name missing"))?;
    let write = context.host_function(operation!("consoleWrite"))?;
    bind_writer(context, console, write, index)?;
    Ok(context.undefined())
}

fn lookup_property(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    let key = context.string_rooted(name);
    context.get_property_rooted(object, key)
}

/// The lazy members' initializer: the global console's members after its writers.
pub(crate) fn load(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let console = facade(context)?;
    super::console_class_shared_vm::install_global_members(
        context,
        console,
        &CONSOLE_KEYS[WRITERS.len()..],
    )?;
    Ok(context.undefined())
}

/// A writing method of the global console: `args` are the writer's index (`WRITERS`), bound
/// ahead of the call's arguments.
pub(crate) fn write(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    write_line(context, args)
}

/// The scalar realm admits one numeric argument only; use the same primitive inspection and
/// stdout path as the full console without constructing its facade or reading `process`.
pub(crate) fn write_scalar_number(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let [value] = args else {
        return Err(RootedError::host(
            "scalar console.log requires one argument",
        ));
    };
    let text = inspect_number(context, *value)? + "\n";
    write_stream(context, Stream::Stdout, &text)
}

/// A writer's call of strings alone (`HostRow::PlainText`, which `NodeHost::function_row`
/// declares for `consoleWrite`): joined by spaces and written, when the console is not
/// indented and no format specifier applies; else `false`, and the call formats (`write`).
pub(crate) fn write_plain(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (&index, args) = args
        .split_first()
        .ok_or_else(|| RootedError::host("console writer without its index"))?;
    let index = context.to_number(index)? as usize;
    let stream = *WRITERS
        .get(index)
        .ok_or_else(|| RootedError::host("console writer index out of range"))?;
    let console = facade(context)?;
    if super::console_class_shared_vm::indentation(context, console)?.is_empty() {
        if let Some(text) = plain_line(context, stream, args)? {
            write_stream(context, stream, &text)?;
            return Ok(context.undefined());
        }
    }
    Ok(context.boolean(false))
}

fn write_line(context: &mut NativeContext<'_>, args: &[RootId]) -> Result<RootId, RootedError> {
    let (&index, args) = args
        .split_first()
        .ok_or_else(|| RootedError::host("console writer without its index"))?;
    let index = context.to_number(index)? as usize;
    let stream = *WRITERS
        .get(index)
        .ok_or_else(|| RootedError::host("console writer index out of range"))?;
    let console = facade(context)?;
    if super::console_class_shared_vm::indentation(context, console)?.is_empty() {
        if let Some(text) = plain_line(context, stream, args)? {
            return write_stream(context, stream, &text);
        }
    }
    let text = super::console_format_shared_vm::format(context, args)?;
    super::console_class_shared_vm::write_text(context, console, stream, &text)
}

/// The line an SDK writer writes to `stream` for `args`, when it needs no format specifier, no
/// colors and no `inspect` beyond what `inspect_primitive` and `inspect_flat` reproduce
/// (`formatWithOptions`: a lone string as it is; strings as they are, every other argument
/// as `inspect` with default options), joined by spaces.
fn plain_line(
    context: &mut NativeContext<'_>,
    stream: Stream,
    args: &[RootId],
) -> Result<Option<String>, RootedError> {
    use quench_runtime::ValueType;
    if let [first, _, ..] = args {
        let first = *first;
        if context
            .string_text(first)?
            .is_some_and(|text| text.contains(FORMAT_SPECIFIER))
        {
            return Ok(None);
        }
    }
    let inspected = args
        .iter()
        .any(|&arg| context.value_type_rooted(arg) != Some(ValueType::String));
    if inspected && (cached(context, INSPECT_LOADED).is_some() || may_colorize(context, stream)?) {
        return Ok(None);
    }
    let mut parts = Vec::with_capacity(args.len());
    for &arg in args {
        let part = match context.value_type_rooted(arg) {
            Some(ValueType::String) => context.string_text(arg)?,
            Some(ValueType::Object) => inspect_flat(context, arg)?,
            _ => inspect_primitive(context, arg)?,
        };
        let Some(part) = part else { return Ok(None) };
        parts.push(part);
    }
    Ok(Some(parts.join(" ") + "\n"))
}

/// `formatPrimitive` with default options for a primitive other than a string; `None` for
/// any other value.
fn inspect_primitive(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<Option<String>, RootedError> {
    use quench_runtime::ValueType;
    Ok(match context.value_type_rooted(value) {
        Some(ValueType::Number) => Some(inspect_number(context, value)?),
        Some(ValueType::BigInt) => Some(context.to_string(value)? + "n"),
        Some(ValueType::Boolean | ValueType::Undefined | ValueType::Null) => {
            Some(context.to_string(value)?)
        }
        _ => None,
    })
}

fn inspect_number(context: &mut NativeContext<'_>, value: RootId) -> Result<String, RootedError> {
    let number = context.to_number(value)?;
    Ok(format_scalar_number(number))
}

/// The numeric-only console path's exact ECMAScript text, shared with closed scalar execution.
pub(crate) fn format_scalar_number(number: f64) -> String {
    quench_runtime::inspect_number(number, str::to_owned, || {
        quench_runtime::number_to_string::format(number)
    })
}

#[path = "console_shared_vm/inspect.rs"]
mod inspect;
#[path = "console_shared_vm/layout.rs"]
mod layout;

pub(crate) use inspect::STRING_LINE_RESERVE;
use inspect::inspect_flat;
pub(crate) use layout::{ENTRY_INDENTATION, SEPARATOR_SPACE, SINGLE_LINE_START};

/// Whether the SDK console could colorize `stream` (`shouldColorize`): `FORCE_COLOR` is set
/// or the stream is a terminal.
fn may_colorize(context: &mut NativeContext<'_>, stream: Stream) -> Result<bool, RootedError> {
    let process = process_object(context)?;
    // `process.env` unread still holds this process's environment, which the variable is read
    // from directly: building the object read every variable (1.35M instructions at start-up).
    let forced = if context.is_pending_lazy_data_property_rooted(process, quench_runtime::static_name!("env"))? {
        force_color_is_set()
    } else {
        let key = context.string_rooted("env");
        let env = context.get_property_rooted(process, key)?;
        let key = context.string_rooted(FORCE_COLOR);
        let force = context.get_property_rooted(env, key)?;
        context.value_type_rooted(force) != Some(quench_runtime::ValueType::Undefined)
    };
    if forced {
        return Ok(true);
    }
    if cached(context, stream.cache_key()).is_none() {
        // An unread stream's `isTTY` is its descriptor's terminal fact.
        return Ok(descriptor_is_terminal(stream));
    }
    let key = context.string_rooted(stream.property());
    let stream = context.get_property_rooted(process, key)?;
    let key = context.string_rooted("isTTY");
    let terminal = context.get_property_rooted(stream, key)?;
    context.truthy_rooted(terminal)
}

/// Whether scalar `console.log` could select the SDK's colored formatter before process.env
/// or stdout has been observed by guest code.
pub(crate) fn scalar_stdout_colorization_possible() -> bool {
    force_color_is_set() || descriptor_is_terminal(Stream::Stdout)
}

fn force_color_is_set() -> bool {
    std::env::var_os(FORCE_COLOR).is_some()
}

fn descriptor_is_terminal(stream: Stream) -> bool {
    is_terminal_fd(stream.descriptor())
}

/// Called as `internal/util/inspect.js` finishes loading (`INSPECT_LOADED`).
pub(crate) fn note_inspect_loaded(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    let marker = context.boolean(true);
    cache(context, INSPECT_LOADED, marker)
}

/// The `write` property name, rooted once: the stream's `write` is still read per line, since
/// user code may reassign it.
fn write_name(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    if let Some(name) = cached(context, WRITE_NAME) {
        return Ok(name);
    }
    let name = context.string_rooted("write");
    cache(context, WRITE_NAME, name)?;
    Ok(name)
}

/// The `process` object the standard streams are properties of.
fn process_object(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    node_state(context)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))
}

/// Writes `text` to `process[stream]`, as the SDK console does, which ignores write errors.
/// A stream no script has read is not cached (its getter caches it on first read), so no
/// `write` can have been reassigned: the text goes straight to the descriptor and the stream
/// stays unbuilt. Otherwise its `write` is read per line, since user code may reassign it.
pub(super) fn write_stream(
    context: &mut NativeContext<'_>,
    stream: Stream,
    text: &str,
) -> Result<RootId, RootedError> {
    let Some(target) = cached(context, stream.cache_key()) else {
        let _ = deliver_stream_bytes(context, stream.descriptor(), text.as_bytes());
        return Ok(context.undefined());
    };
    let key = write_name(context)?;
    let write = context.get_property_rooted(target, key)?;
    let text = context.string_rooted(text);
    let _ = context.call_rooted(write, target, &[text]);
    Ok(context.undefined())
}

/// The `console` module: the global console itself.
pub(crate) fn module(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let console = facade(context)?;
    context.materialize_lazy_data_property_rooted(console, CONSOLE_KEYS[WRITERS.len()].0)?;
    Ok(console)
}
