//! The `tty` module: `isatty` and the terminal streams `ReadStream` and `WriteStream`,
//! duplex streams over a terminal descriptor, with their window size, color depth and
//! cursor helpers.

use super::stream_shared_vm::{inherit, put_bool};
use crate::host::shared_vm::MarkedOperation;
use crate::modules::event_target_shared_vm::{
    Attrs, DataValue, FunctionName, Key, Member, Method, MethodData, install_members,
};
use crate::modules::js::node_state;
use crate::modules::js::{Context, Outcome, arg, call_method, get, is_undefined, put};
use quench_runtime::{NativeContext, RootId, RootedError, Value};

const MODULE_CACHE: &str = "\0builtin:tty";

use super::color_depth::{Environment, color_depth};

#[path = "tty_shared_vm/terminal_io.rs"]
mod terminal_io;
pub(crate) use terminal_io::{
    READ_CHUNK_BYTES, cursor_helper, get_window_size, read, read_retry, refresh_size, set_raw_mode,
    write,
};

/// The colors `hasColors()` asks about by default.
const DEFAULT_COLOR_COUNT: f64 = 16.0;
/// The fewest colors `hasColors(count)` accepts.
const MINIMUM_COLOR_COUNT: f64 = 2.0;

/// A JavaScript object read as an environment.
struct ObjectEnvironment<'c, 'a> {
    context: std::cell::RefCell<&'c mut Context<'a>>,
    object: RootId,
}

impl Environment for ObjectEnvironment<'_, '_> {
    type Text = String;

    fn variable(&self, name: &str) -> Option<String> {
        let mut context = self.context.borrow_mut();
        let value = context.get_named_property_rooted(self.object, name).ok()?;
        if is_undefined(&context, value) {
            return None;
        }
        context.to_string(value).ok()
    }

    fn has(&self, name: &str) -> bool {
        let mut context = self.context.borrow_mut();
        context
            .has_own_property_rooted(self.object, name)
            .unwrap_or(false)
    }
}

fn environment_object(c: &mut Context<'_>, given: RootId) -> Outcome {
    if !is_undefined(c, given) {
        return Ok(given);
    }
    let global = c.global_root()?;
    let process = get(c, global, "process")?;
    get(c, process, "env")
}

fn depth_of(c: &mut Context<'_>, env: RootId) -> Result<f64, RootedError> {
    let env = environment_object(c, env)?;
    let environment = ObjectEnvironment {
        context: std::cell::RefCell::new(c),
        object: env,
    };
    Ok(color_depth(&environment))
}

/// `WriteStream.prototype.getColorDepth([env])`.
pub(crate) fn get_color_depth(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let env = arg(c, args, 0);
    let depth = depth_of(c, env)?;
    Ok(c.number(depth))
}

/// `WriteStream.prototype.hasColors([count][, env])`.
pub(crate) fn has_colors(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (count, mut env) = (arg(c, args, 0), arg(c, args, 1));
    let count = if is_undefined(c, env) && (is_undefined(c, count) || c.is_object_rooted(count)?) {
        env = count;
        DEFAULT_COLOR_COUNT
    } else {
        let maximum = c.number(super::buffer_module::MAX_LENGTH);
        super::util_shared_vm::validate_integer(c, count, "count", MINIMUM_COLOR_COUNT, maximum)?
    };
    let depth = depth_of(c, env)?;
    Ok(c.boolean(count <= depth.exp2()))
}

// ---------------------------------------------------------------------------------------
// Descriptors
// ---------------------------------------------------------------------------------------

/// `isatty(fd)`.
pub(crate) fn isatty(context: &mut NativeContext<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let terminal = args
        .first()
        .and_then(|root| context.rooted_value(*root))
        .and_then(Value::as_number)
        .filter(|fd| fd.fract() == 0.0 && (0.0..=f64::from(i32::MAX)).contains(fd))
        .is_some_and(|fd| super::tty_state::is_terminal_fd(fd as i32));
    Ok(context.boolean(terminal))
}

/// The descriptor a stream is made over: `fd >> 0 === fd && fd >= 0`, and a terminal.
fn terminal_descriptor(c: &mut Context<'_>, value: RootId) -> Result<i32, RootedError> {
    let number = c.rooted_value(value).and_then(|value| value.as_number());
    let Some(fd) =
        number.filter(|fd| fd.fract() == 0.0 && (0.0..=f64::from(i32::MAX)).contains(fd))
    else {
        let shown = c.to_string(value)?;
        let built = c
            .range_error_rooted(&format!("\"fd\" must be a positive integer: {shown}"))
            .and_then(|error| {
                super::node_errors_shared_vm::decorate_range_error(
                    c,
                    error,
                    crate::modules::codes::INVALID_FD,
                )?;
                Ok(error)
            });
        return Err(thrown(c, built));
    };
    let fd = fd as i32;
    if !super::tty_state::is_terminal_fd(fd) {
        return Err(init_failed(c));
    }
    Ok(fd)
}

fn thrown(c: &mut Context<'_>, built: Outcome) -> RootedError {
    match built {
        Ok(error) => c.throw(error),
        Err(error) => error,
    }
}

/// `ERR_TTY_INIT_FAILED`: `uv_tty_init` refused a descriptor that is not a terminal.
fn init_failed(c: &mut Context<'_>) -> RootedError {
    let built = (|| {
        let (errno, code, description) = super::util_system_error_shared_vm::UV_ERRORS
            .iter()
            .copied()
            .find(|(errno, ..)| *errno == -libc::EINVAL)
            .ok_or_else(|| RootedError::host("EINVAL missing from the uv error table"))?;
        const SYSCALL: &str = "uv_tty_init";
        let error = c.error_rooted(&format!(
            "TTY initialization failed: {SYSCALL} returned {code} ({description})"
        ))?;
        super::node_errors_shared_vm::decorate_error(
            c,
            error,
            crate::modules::codes::TTY_INIT_FAILED,
        )?;
        let name = c.string_rooted("SystemError");
        install_members(c, error, &ERROR_NAME, Attrs::HIDDEN, &[name])?;
        let info = c.object_rooted()?;
        let errno = c.number(f64::from(errno));
        put(c, info, "errno", errno)?;
        let code = c.string_rooted(code);
        put(c, info, "code", code)?;
        let message = c.string_rooted(description);
        put(c, info, "message", message)?;
        let syscall = c.string_rooted(SYSCALL);
        put(c, info, "syscall", syscall)?;
        put(c, error, "info", info)?;
        put(c, error, "errno", errno)?;
        put(c, error, "syscall", syscall)?;
        Ok(error)
    })();
    thrown(c, built)
}

/// The terminal's `[columns, rows]`, or `None` when the size is unknown.
fn window_size(fd: i32) -> Option<(u16, u16)> {
    // SAFETY: TIOCGWINSZ writes one `winsize` into the pointer it is given.
    let mut size: libc::winsize = unsafe { std::mem::zeroed() };
    let result = unsafe { libc::ioctl(fd, libc::TIOCGWINSZ, &mut size) };
    (result == 0).then_some((size.ws_col, size.ws_row))
}

fn descriptor(c: &mut Context<'_>, stream: RootId) -> Result<i32, RootedError> {
    let fd = get(c, stream, "fd")?;
    Ok(c.to_number(fd)? as i32)
}

/// The `Duplex` the streams extend.
fn duplex(c: &mut Context<'_>) -> Outcome {
    let stream = super::stream_shared_vm::module(c)?;
    get(c, stream, "Duplex")
}

/// `Duplex.call(this, { readableHighWaterMark: 0, ...options })`.
fn initialize_duplex(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let defaults = c.object_rooted()?;
    super::stream_shared_vm::put_number(c, defaults, "readableHighWaterMark", 0.0)?;
    let global = c.global_root()?;
    let object = get(c, global, "Object")?;
    let merged = c.object_rooted()?;
    let merged = call_method(c, object, "assign", &[merged, defaults, options])?;
    let class = duplex(c)?;
    c.call_rooted(class, this, &[merged])?;
    Ok(())
}

use crate::modules::js::needs_new;

/// `new ReadStream(fd[, options])`.
pub(crate) fn read_stream(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (fd, options) = (arg(c, args, 0), arg(c, args, 1));
    if let Some(class) = needs_new(c, this)? {
        return c.construct_rooted(class, class, &[fd, options]);
    }
    let fd = terminal_descriptor(c, fd)?;
    initialize_duplex(c, this, options)?;
    let fd = c.number(f64::from(fd));
    put(c, this, "fd", fd)?;
    put_bool(c, this, "isRaw", false)?;
    put_bool(c, this, "isTTY", true)?;
    Ok(c.undefined())
}

/// `new WriteStream(fd)`.
pub(crate) fn write_stream(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let fd = arg(c, args, 0);
    if let Some(class) = needs_new(c, this)? {
        return c.construct_rooted(class, class, &[fd]);
    }
    let fd = terminal_descriptor(c, fd)?;
    let options = c.object_rooted()?;
    initialize_duplex(c, this, options)?;
    let fd_value = c.number(f64::from(fd));
    put(c, this, "fd", fd_value)?;
    if let Some((columns, rows)) = window_size(fd) {
        super::stream_shared_vm::put_number(c, this, "columns", f64::from(columns))?;
        super::stream_shared_vm::put_number(c, this, "rows", f64::from(rows))?;
    }
    Ok(c.undefined())
}

/// The cursor helpers, each `readline`'s function of that name.
const CURSOR_HELPERS: [&str; 4] = ["cursorTo", "moveCursor", "clearLine", "clearScreenDown"];

/// A method named by the empty string, as these terminal methods are named.
const fn nameless(name: &'static str, op: MarkedOperation, data: MethodData) -> Member {
    Member::Method(Method::named(name, op, data).with_function_name(FunctionName::Empty))
}

fn class(
    c: &mut Context<'_>,
    name: &str,
    operation: quench_runtime::HostFunctionId,
    parent: RootId,
) -> Outcome {
    let data = c.array_rooted(&[])?;
    let constructor = c.host_constructor_named_with_data(operation, name, data)?;
    put(c, data, "0", constructor)?;
    inherit(c, constructor, parent)?;
    Ok(constructor)
}

/// The `name` a `SystemError` carries: writable and configurable, not enumerable.
const ERROR_NAME: [Member; 1] = [Member::Data(Key::Name("name"), DataValue::Capture(0))];

/// `ReadStream.prototype.setRawMode`.
const READ_METHODS: [Member; 1] = [nameless(
    "setRawMode",
    crate::host::shared_vm::marked_operation!("ttySetRawMode"),
    MethodData::Plain,
)];

/// `ReadStream.prototype._read`, the pump, which is not enumerable.
const READ_PUMP: [Member; 1] = [Member::method(
    "_read",
    crate::host::shared_vm::marked_operation!("ttyRead"),
    MethodData::Plain,
)];

/// `WriteStream.prototype`'s `isTTY` and color depth and color count helpers.
const WRITE_FLAG_AND_COLORS: [Member; 4] = [
    Member::Data(Key::Name("isTTY"), DataValue::Boolean(true)),
    nameless(
        "getColorDepth",
        crate::host::shared_vm::marked_operation!("ttyGetColorDepth"),
        MethodData::Plain,
    ),
    nameless(
        "hasColors",
        crate::host::shared_vm::marked_operation!("ttyHasColors"),
        MethodData::Plain,
    ),
    nameless(
        "_refreshSize",
        crate::host::shared_vm::marked_operation!("ttyRefreshSize"),
        MethodData::Plain,
    ),
];

/// `WriteStream.prototype.getWindowSize`.
const WINDOW_SIZE: [Member; 1] = [nameless(
    "getWindowSize",
    crate::host::shared_vm::marked_operation!("ttyGetWindowSize"),
    MethodData::Plain,
)];

/// `WriteStream.prototype._write`, the pump, which is not enumerable.
const WRITE_PUMP: [Member; 1] = [Member::method(
    "_write",
    crate::host::shared_vm::marked_operation!("ttyWrite"),
    MethodData::Plain,
)];

/// The `ReadStream` prototype: `setRawMode` and the `_read` pump.
fn install_read_prototype(c: &mut Context<'_>, read_class: RootId) -> Result<(), RootedError> {
    let read_prototype = get(c, read_class, "prototype")?;
    install_members(c, read_prototype, &READ_METHODS, Attrs::ENUMERABLE, &[])?;
    install_members(c, read_prototype, &READ_PUMP, Attrs::HIDDEN, &[])
}

/// Each cursor helper, named by the empty string and bound to its own name, on the
/// `WriteStream` prototype.
fn install_cursor_helpers(c: &mut Context<'_>, target: RootId) -> Result<(), RootedError> {
    let helpers: Vec<Member> = CURSOR_HELPERS
        .into_iter()
        .map(|name| {
            nameless(
                name,
                crate::host::shared_vm::marked_operation!("ttyCursorHelper"),
                MethodData::Text(name),
            )
        })
        .collect();
    install_members(c, target, &helpers, Attrs::ENUMERABLE, &[])
}

/// The `WriteStream` prototype: `isTTY`, the color, size and cursor helpers, and `_write`.
fn install_write_prototype(c: &mut Context<'_>, write_class: RootId) -> Result<(), RootedError> {
    let write_prototype = get(c, write_class, "prototype")?;
    install_members(
        c,
        write_prototype,
        &WRITE_FLAG_AND_COLORS,
        Attrs::ENUMERABLE,
        &[],
    )?;
    install_cursor_helpers(c, write_prototype)?;
    install_members(c, write_prototype, &WINDOW_SIZE, Attrs::ENUMERABLE, &[])?;
    install_members(c, write_prototype, &WRITE_PUMP, Attrs::HIDDEN, &[])
}

/// Creates the `ReadStream` and `WriteStream` classes over `Duplex`, with their prototypes installed.
fn stream_classes(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    let parent = duplex(c)?;
    let read_class = class(
        c,
        "ReadStream",
        crate::host::shared_vm::operation!("ttyReadStream"),
        parent,
    )?;
    let write_class = class(
        c,
        "WriteStream",
        crate::host::shared_vm::operation!("ttyWriteStream"),
        parent,
    )?;
    install_read_prototype(c, read_class)?;
    install_write_prototype(c, write_class)?;
    Ok((read_class, write_class))
}

/// `tty`'s exports in Node's order: `isatty`, then the classes, which are the captured values.
const MODULE_MEMBERS: [Member; 3] = [
    Member::method(
        "isatty",
        crate::host::shared_vm::marked_operation!("ttyIsatty"),
        MethodData::Plain,
    ),
    Member::Data(Key::Name("ReadStream"), DataValue::Capture(0)),
    Member::Data(Key::Name("WriteStream"), DataValue::Capture(1)),
];

pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    let shared = node_state(c);
    if let Some(module) = shared
        .borrow()
        .apis
        .builtin_cache
        .get(MODULE_CACHE)
        .copied()
    {
        return Ok(module);
    }
    let (read_class, write_class) = stream_classes(c)?;
    let module = c.object_rooted()?;
    install_members(
        c,
        module,
        &MODULE_MEMBERS,
        Attrs::ENUMERABLE,
        &[read_class, write_class],
    )?;
    let retained = c.retain(module)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(MODULE_CACHE.to_owned(), retained);
    Ok(module)
}
