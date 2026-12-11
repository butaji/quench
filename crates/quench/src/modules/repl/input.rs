//! A REPL's input lines: a line is a `.`-command or code evaluated with the lines a
//! recoverable error buffered, and an evaluation's completion writes its result, buffers
//! more input, or reports its error.
use super::errors::{get_recoverable_cause, is_recoverable, report_error};
use super::prompt::display_prompt;
use super::*;
use crate::modules::js::{Context, call_method, get, is_nullish, node_state, set};
use quench_runtime::{RootId, RootedError};

/// Node's message for `.`-input that names no command.
const INVALID_KEYWORD: &str = "Invalid REPL keyword\n";

pub(super) fn buffered(c: &mut Context<'_>, server: RootId) -> Result<String, RootedError> {
    match crate::modules::private_slots::read(c, server, BUFFERED)? {
        Some(value) => Ok(c.string_text(value)?.unwrap_or_default()),
        None => Ok(String::new()),
    }
}

pub(super) fn set_buffered(
    c: &mut Context<'_>,
    server: RootId,
    text: &str,
) -> Result<(), RootedError> {
    let text = c.string_rooted(text);
    crate::modules::private_slots::write(c, server, BUFFERED, text)
}

/// A line of input: a `.`-command, or code to evaluate with what is buffered.
pub(crate) fn on_line(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let server = c.host_function_data()?;
    let undefined = c.undefined();
    let line = match args.first().copied() {
        Some(line) => c.string_text(line)?.unwrap_or_default(),
        None => String::new(),
    };
    let trimmed = line.trim();
    let pending = buffered(c, server)?;
    if is_dot_command(trimmed) && run_dot_command(c, server, trimmed, &line, &pending)? {
        return Ok(undefined);
    }
    evaluate_input(c, server, &format!("{pending}{line}\n"), &line)?;
    Ok(undefined)
}

/// A `.`-command line: a dot that does not start `..`, and is not a number such as `.5`.
fn is_dot_command(trimmed: &str) -> bool {
    trimmed.starts_with('.') && !trimmed[1..].starts_with('.') && trimmed.parse::<f64>().is_err()
}

/// Runs the `.`-command `trimmed`, or reports an unknown keyword when nothing is buffered.
/// Returns whether the line was handled; otherwise it is evaluated as code.
fn run_dot_command(
    c: &mut Context<'_>,
    server: RootId,
    trimmed: &str,
    line: &str,
    pending: &str,
) -> Result<bool, RootedError> {
    let body = &trimmed[1..];
    let (keyword, rest) = body
        .split_once(char::is_whitespace)
        .map_or((body, ""), |(keyword, rest)| (keyword, rest.trim_start()));
    let commands = get(c, server, "commands")?;
    let command = get(c, commands, keyword)?;
    if c.is_object_rooted(command)? {
        let action = get(c, command, "action")?;
        let rest = c.string_rooted(rest);
        c.call_rooted(action, server, &[rest])?;
        return Ok(true);
    }
    if !pending.is_empty() {
        return Ok(false);
    }
    write(c, server, INVALID_KEYWORD)?;
    let null = c.null();
    let finish = finisher(c, server, line)?;
    let undefined = c.undefined();
    c.call_rooted(finish, undefined, &[null])?;
    Ok(true)
}

/// Evaluates `code` in the server's context, its completion reported for the input `line`.
pub(super) fn evaluate_input(
    c: &mut Context<'_>,
    server: RootId,
    code: &str,
    line: &str,
) -> Result<(), RootedError> {
    let evaluate = get(c, server, "eval")?;
    let context = get(c, server, "context")?;
    let code = c.string_rooted(code);
    let resource = resource_name(c)?;
    let finish = finisher(c, server, line)?;
    c.call_rooted(evaluate, server, &[code, context, resource, finish])?;
    Ok(())
}

/// The `finish` callback of one input line.
fn finisher(c: &mut Context<'_>, server: RootId, line: &str) -> Result<RootId, RootedError> {
    let line = c.string_rooted(line);
    let data = c.array_rooted(&[server, line])?;
    function(
        c,
        crate::host::shared_vm::operation!("replFinish"),
        "finish",
        data,
    )
}

/// The next `REPLn` resource name, numbered across every REPL of the process.
fn resource_name(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let shared = node_state(c);
    let number = {
        let mut state = shared.borrow_mut();
        state.loader.repl_resources += 1;
        state.loader.repl_resources
    };
    Ok(c.string_rooted(&format!("{RESOURCE_PREFIX}{number}")))
}

/// An evaluation's callback: buffer a recoverable error, report another, or write the result.
pub(crate) fn finish(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let server = get(c, data, "0")?;
    let line = get(c, data, "1")?;
    let line = c.string_text(line)?.unwrap_or_default();
    let undefined = c.undefined();
    let lines = get(c, server, "lines")?;
    let line_value = c.string_rooted(&line);
    call_method(c, lines, "push", &[line_value])?;
    let source = format!("{}{line}\n", buffered(c, server)?);
    if let Some(error) = args.first().copied().filter(|error| !is_nullish(c, *error)) {
        report_evaluation_error(c, server, error, &source)?;
        return Ok(undefined);
    }
    set_buffered(c, server, "")?;
    // Only an evaluation's completion carries a result; `finish(null)` prints nothing.
    if let [_, result] = args {
        write_result(c, server, *result)?;
    }
    display_prompt(c, server, &[])?;
    Ok(undefined)
}

/// A failed evaluation: a recoverable error buffers the source for more input, another is
/// reported (its cause when it wraps a `Recoverable`).
fn report_evaluation_error(
    c: &mut Context<'_>,
    server: RootId,
    error: RootId,
    source: &str,
) -> Result<(), RootedError> {
    if is_recoverable(c, error)? {
        set_buffered(c, server, source)?;
        display_prompt(c, server, &[])?;
        return Ok(());
    }
    let error = match get_recoverable_cause(c, error)? {
        Some(cause) => cause,
        None => error,
    };
    report_error(c, server, error, Some(source))
}

/// Writes a completed evaluation's result with the writer, and remembers it as `_` unless
/// `_` is assigned or the result is an ignored `undefined`.
fn write_result(c: &mut Context<'_>, server: RootId, result: RootId) -> Result<(), RootedError> {
    let ignore = get(c, server, "ignoreUndefined")?;
    if c.truthy_rooted(ignore)?
        && c.rooted_value(result)
            .is_some_and(|value| value.is_undefined())
    {
        return Ok(());
    }
    let assigned = get(c, server, "underscoreAssigned")?;
    if !c.truthy_rooted(assigned)? {
        set(c, server, "last", result)?;
    }
    let writer = get(c, server, "writer")?;
    let text = c.call_rooted(writer, server, &[result])?;
    let text = c.to_string(text)?;
    write(c, server, &format!("{text}\n"))
}
