//! The console methods' effects (`Console.prototype` in `lib/internal/console/constructor.js`):
//! each method runs against its console's state (`run`), with the timers, counters, group
//! indentation and tables it keeps.
use super::*;
use crate::modules::console_format_shared_vm::{self as format, Options};
use crate::modules::console_shared_vm::Stream;
use crate::modules::js::{arg, get, node_state, put, Context};
use quench_runtime::{RootId, RootedError};

/// The label of a timer or counter called without one.
const DEFAULT_LABEL: &str = "default";
const TRACE_NAME: &str = "Trace";
/// `console.clear`'s `cursorTo(0, 0)` and `clearScreenDown`.
const CLEAR_SCREEN: &str = "\x1b[1;1H\x1b[0J";
/// Milliseconds per second, minute and hour (`formatTime`).
const SECOND_MS: f64 = 1000.0;
const MINUTE_MS: f64 = 60.0 * SECOND_MS;
const HOUR_MS: f64 = 60.0 * MINUTE_MS;
/// `formatTime`'s fraction digits.
const TIME_DIGITS: usize = 3;

/// A console method (the function data of its host function, by position in `ALL`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Method {
    Log,
    Warn,
    Dir,
    Time,
    TimeEnd,
    TimeLog,
    Trace,
    Assert,
    Clear,
    Count,
    CountReset,
    Group,
    GroupEnd,
    Table,
}

impl Method {
    pub(super) const ALL: [Method; 14] = [
        Method::Log,
        Method::Warn,
        Method::Dir,
        Method::Time,
        Method::TimeEnd,
        Method::TimeLog,
        Method::Trace,
        Method::Assert,
        Method::Clear,
        Method::Count,
        Method::CountReset,
        Method::Group,
        Method::GroupEnd,
        Method::Table,
    ];

    pub(super) fn code(self) -> f64 {
        Self::ALL
            .iter()
            .position(|method| *method == self)
            .unwrap_or_default() as f64
    }
}

/// `Console.prototype`'s keys in Node's order: (key, function name, method, length). The
/// `dirxml` and `groupCollapsed` aliases keep their target's name.
pub(super) const PROTOTYPE_KEYS: [(&str, &str, Method, f64); 19] = [
    ("log", "log", Method::Log, 0.0),
    ("info", "info", Method::Log, 0.0),
    ("debug", "debug", Method::Log, 0.0),
    ("warn", "warn", Method::Warn, 0.0),
    ("error", "error", Method::Warn, 0.0),
    ("dir", "dir", Method::Dir, 2.0),
    ("time", "time", Method::Time, 0.0),
    ("timeEnd", "timeEnd", Method::TimeEnd, 0.0),
    ("timeLog", "timeLog", Method::TimeLog, 0.0),
    ("trace", "trace", Method::Trace, 0.0),
    ("assert", "assert", Method::Assert, 1.0),
    ("clear", "clear", Method::Clear, 0.0),
    ("count", "count", Method::Count, 0.0),
    ("countReset", "countReset", Method::CountReset, 0.0),
    ("group", "group", Method::Group, 0.0),
    ("groupEnd", "groupEnd", Method::GroupEnd, 0.0),
    ("table", "table", Method::Table, 2.0),
    ("dirxml", "log", Method::Log, 0.0),
    ("groupCollapsed", "group", Method::Group, 0.0),
];

/// `method` run against `console` with `args`.
pub(super) fn run(
    c: &mut Context<'_>,
    console: RootId,
    method: Method,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    match method {
        Method::Log | Method::Warn => log(c, console, method, args)?,
        Method::Dir => dir(c, console, args)?,
        Method::Time => time(c, console, args)?,
        Method::TimeEnd | Method::TimeLog => time_end(c, console, method, args)?,
        Method::Trace => trace(c, console, args)?,
        Method::Assert => assert(c, console, args)?,
        Method::Clear => clear(c, console)?,
        Method::Count | Method::CountReset => counter(c, console, method, args)?,
        Method::Group | Method::GroupEnd => grouping(c, console, method, args)?,
        Method::Table => tabulate(c, console, args)?,
    }
    Ok(c.undefined())
}

/// `console.count` and `console.countReset`.
fn counter(
    c: &mut Context<'_>,
    console: RootId,
    method: Method,
    args: &[RootId],
) -> Result<(), RootedError> {
    if method == Method::Count {
        count(c, console, args)
    } else {
        count_reset(c, console, args)
    }
}

/// `console.group` and `console.groupEnd`.
fn grouping(
    c: &mut Context<'_>,
    console: RootId,
    method: Method,
    args: &[RootId],
) -> Result<(), RootedError> {
    if method == Method::Group {
        group(c, console, args)
    } else {
        group_end(c, console)
    }
}

/// `console.log` and `console.warn`: `args` formatted, written to stdout or stderr.
fn log(
    c: &mut Context<'_>,
    console: RootId,
    method: Method,
    args: &[RootId],
) -> Result<(), RootedError> {
    let text = format::format(c, args)?;
    let stream = if method == Method::Log {
        Stream::Stdout
    } else {
        Stream::Stderr
    };
    write_text(c, console, stream, &text)?;
    Ok(())
}

/// `console.dir(value, options)`: `value` inspected with `options`, written to stdout.
fn dir(c: &mut Context<'_>, console: RootId, args: &[RootId]) -> Result<(), RootedError> {
    let value = arg(c, args, 0);
    let given = arg(c, args, 1);
    let options = dir_options(c, given)?;
    let text = format::inspect(c, value, options)?;
    write_text(c, console, Stream::Stdout, &text)?;
    Ok(())
}

/// The inspect options `console.dir`'s `options` object gives: `depth` and `customInspect`.
fn dir_options(c: &mut Context<'_>, given: RootId) -> Result<Options, RootedError> {
    let mut options = Options {
        custom_inspect: false,
        ..Options::default()
    };
    if c.is_object_rooted(given)? {
        let depth = get(c, given, "depth")?;
        match c.rooted_value(depth) {
            Some(depth) if depth.is_null() => options.depth = None,
            Some(depth) => {
                if let Some(depth) = depth.as_number() {
                    options.depth = Some(depth);
                }
            }
            None => {}
        }
        let custom = get(c, given, "customInspect")?;
        if let Some(custom) = c.rooted_value(custom).and_then(|value| value.as_bool()) {
            options.custom_inspect = custom;
        }
    }
    Ok(options)
}

/// `console.time(label)`: starts the label's timer, warning when it already runs.
fn time(c: &mut Context<'_>, console: RootId, args: &[RootId]) -> Result<(), RootedError> {
    let label = label(c, args)?;
    let timers = table(c, console, TIMERS)?;
    if !absent(c, timers, &label)? {
        return warn_process(
            c,
            &format!("Label '{label}' already exists for console.time()"),
        );
    }
    let start = now(c)?;
    let start = c.number(start);
    put(c, timers, &label, start)?;
    Ok(())
}

/// `console.timeEnd(label)` and `console.timeLog(label, ...args)`: logs the label's elapsed
/// time, and for `timeEnd` ends the timer.
fn time_end(
    c: &mut Context<'_>,
    console: RootId,
    method: Method,
    args: &[RootId],
) -> Result<(), RootedError> {
    let label = label(c, args)?;
    let timers = table(c, console, TIMERS)?;
    if absent(c, timers, &label)? {
        let name = if method == Method::TimeEnd {
            "timeEnd"
        } else {
            "timeLog"
        };
        return warn_process(c, &format!("No such label '{label}' for console.{name}()"));
    }
    let start = get(c, timers, &label)?;
    let elapsed = now(c)? - c.to_number(start)?;
    let mut line = vec![
        c.string_rooted("%s: %s"),
        c.string_rooted(&label),
        c.string_rooted(&format_time(elapsed)),
    ];
    if method == Method::TimeEnd {
        let key = c.string_rooted(&label);
        c.delete_property_rooted(timers, key)?;
    } else {
        line.extend_from_slice(args.get(1..).unwrap_or_default());
    }
    run(c, console, Method::Log, &line)?;
    Ok(())
}

/// `console.trace(...args)`: the message with its stack, written as a warning.
fn trace(c: &mut Context<'_>, console: RootId, args: &[RootId]) -> Result<(), RootedError> {
    let message = format::format(c, args)?;
    let trace = c.object_rooted()?;
    let name = c.string_rooted(TRACE_NAME);
    put(c, trace, "name", name)?;
    let message = c.string_rooted(&message);
    put(c, trace, "message", message)?;
    let global = c.global_root()?;
    let error = get(c, global, "Error")?;
    let capture = get(c, error, "captureStackTrace")?;
    c.call_rooted(capture, error, &[trace])?;
    let stack = get(c, trace, "stack")?;
    run(c, console, Method::Warn, &[stack])?;
    Ok(())
}

/// `console.assert(value, ...args)`: when `value` is falsy, warns `Assertion failed`, with the
/// first argument after it.
fn assert(c: &mut Context<'_>, console: RootId, args: &[RootId]) -> Result<(), RootedError> {
    let expression = arg(c, args, 0);
    if c.truthy_rooted(expression)? {
        return Ok(());
    }
    let mut rest = args.get(1..).unwrap_or_default().to_vec();
    let head = match rest.first() {
        Some(&first) => {
            let first = c.to_string(first)?;
            format!("Assertion failed: {first}")
        }
        None => "Assertion failed".to_owned(),
    };
    let head = c.string_rooted(&head);
    match rest.first_mut() {
        Some(first) => *first = head,
        None => rest.push(head),
    }
    run(c, console, Method::Warn, &rest)?;
    Ok(())
}

/// `console.clear()`: clears a terminal stream's screen and resets the group indentation.
fn clear(c: &mut Context<'_>, console: RootId) -> Result<(), RootedError> {
    let global = crate::modules::console_shared_vm::facade(c)?;
    let stream = if c.strict_equal_rooted(console, global)? {
        let process = node_state(c)
            .borrow()
            .process
            .module
            .ok_or_else(|| RootedError::host("process is not initialized"))?;
        get(c, process, "stdout")?
    } else {
        get(c, console, "_stdout")?
    };
    let terminal = get(c, stream, "isTTY")?;
    if c.truthy_rooted(terminal)? {
        let state = state(c, console)?;
        let empty = c.string_rooted("");
        put(c, state, INDENT, empty)?;
        let write = get(c, stream, "write")?;
        let text = c.string_rooted(CLEAR_SCREEN);
        c.call_rooted(write, stream, &[text])?;
    }
    Ok(())
}

/// `console.count(label)`: counts the label and logs its count.
fn count(c: &mut Context<'_>, console: RootId, args: &[RootId]) -> Result<(), RootedError> {
    let label = label(c, args)?;
    let counts = table(c, console, COUNTS)?;
    let count = get(c, counts, &label)?;
    let count = if c
        .rooted_value(count)
        .is_some_and(|value| value.is_undefined())
    {
        1.0
    } else {
        c.to_number(count)? + 1.0
    };
    let value = c.number(count);
    put(c, counts, &label, value)?;
    let line = c.string_rooted(&format!("{label}: {count}"));
    run(c, console, Method::Log, &[line])?;
    Ok(())
}

/// `console.countReset(label)`: restarts the label's count, warning when it has none.
fn count_reset(c: &mut Context<'_>, console: RootId, args: &[RootId]) -> Result<(), RootedError> {
    let label = label(c, args)?;
    let counts = table(c, console, COUNTS)?;
    if absent(c, counts, &label)? {
        return warn_process(c, &format!("Count for '{label}' does not exist"));
    }
    let key = c.string_rooted(&label);
    c.delete_property_rooted(counts, key)?;
    Ok(())
}

/// `console.group(...args)`: logs `args` when given, then indents the following lines.
fn group(c: &mut Context<'_>, console: RootId, args: &[RootId]) -> Result<(), RootedError> {
    if !args.is_empty() {
        run(c, console, Method::Log, args)?;
    }
    let state = state(c, console)?;
    let indent = get(c, state, INDENT)?;
    let indent = c.to_string(indent)?;
    let width = get(c, state, INDENT_WIDTH)?;
    let width = c.to_number(width)? as usize;
    let deeper = c.string_rooted(&format!("{indent}{}", " ".repeat(width)));
    put(c, state, INDENT, deeper)?;
    Ok(())
}

/// `console.groupEnd()`: removes one level of group indentation.
fn group_end(c: &mut Context<'_>, console: RootId) -> Result<(), RootedError> {
    let state = state(c, console)?;
    let indent = get(c, state, INDENT)?;
    let indent = c.to_string(indent)?;
    let width = get(c, state, INDENT_WIDTH)?;
    let width = c.to_number(width)? as usize;
    let shallower = c.string_rooted(&indent[..indent.len().saturating_sub(width)]);
    put(c, state, INDENT, shallower)?;
    Ok(())
}

/// `console.table(data, properties)`: the table of an object's rows, or `data` logged as it is.
fn tabulate(c: &mut Context<'_>, console: RootId, args: &[RootId]) -> Result<(), RootedError> {
    let data = arg(c, args, 0);
    let properties = arg(c, args, 1);
    if !c
        .rooted_value(properties)
        .is_some_and(|value| value.is_undefined())
        && !c.is_array_rooted(properties)?
    {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c,
            properties,
            "properties",
            "Array",
        )?);
    }
    if !c.is_object_rooted(data)? {
        run(c, console, Method::Log, &[data])?;
        return Ok(());
    }
    let rendered = crate::modules::console_table::text(c, data, properties)?;
    let line = c.string_rooted(&rendered);
    run(c, console, Method::Log, &[line])?;
    Ok(())
}

fn label(c: &mut Context<'_>, args: &[RootId]) -> Result<String, RootedError> {
    match args.first() {
        Some(&label)
            if !c
                .rooted_value(label)
                .is_some_and(|value| value.is_undefined()) =>
        {
            c.to_string(label)
        }
        _ => Ok(DEFAULT_LABEL.to_owned()),
    }
}

fn warn_process(c: &mut Context<'_>, message: &str) -> Result<(), RootedError> {
    let warning = c.string_rooted(message);
    crate::modules::event_target_shared_vm::emit_warning(c, warning)
}

fn now(c: &mut Context<'_>) -> Result<f64, RootedError> {
    let undefined = c.undefined();
    let now = crate::modules::perf_hooks::now(c, undefined, &[])?;
    c.to_number(now)
}

/// `formatTime(ms)`.
fn format_time(milliseconds: f64) -> String {
    let mut ms = milliseconds;
    let (mut hours, mut minutes, mut seconds) = (0.0, 0.0, 0.0);
    if ms >= SECOND_MS {
        if ms >= MINUTE_MS {
            if ms >= HOUR_MS {
                hours = (ms / HOUR_MS).floor();
                ms %= HOUR_MS;
            }
            minutes = (ms / MINUTE_MS).floor();
            ms %= MINUTE_MS;
        }
        seconds = ms / SECOND_MS;
    }
    if hours != 0.0 || minutes != 0.0 {
        let fixed = format!("{seconds:.TIME_DIGITS$}");
        let (whole, fraction) = fixed.split_once('.').unwrap_or((&fixed, ""));
        let lead = if hours != 0.0 {
            format!("{hours}:{minutes:02}")
        } else {
            format!("{minutes}")
        };
        let unit = if hours != 0.0 { "h:m" } else { "" };
        return format!("{lead}:{whole:0>2}.{fraction} ({unit}m:ss.mmm)");
    }
    if seconds != 0.0 {
        return format!("{seconds:.TIME_DIGITS$}s");
    }
    let rounded: f64 = format!("{ms:.TIME_DIGITS$}").parse().unwrap_or(ms);
    format!("{rounded}ms")
}

fn table(c: &mut Context<'_>, console: RootId, name: &str) -> Result<RootId, RootedError> {
    let state = state(c, console)?;
    get(c, state, name)
}

/// Whether `table` has no entry `name`.
fn absent(c: &mut Context<'_>, table: RootId, name: &str) -> Result<bool, RootedError> {
    let value = get(c, table, name)?;
    Ok(c.rooted_value(value)
        .is_some_and(|value| value.is_undefined()))
}
