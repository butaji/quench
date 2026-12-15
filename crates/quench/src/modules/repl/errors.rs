//! The REPL's error reports: the `Recoverable` class of a syntax error more input can
//! complete, and the `Uncaught` report an error is written as.
use super::input::set_buffered;
use super::prompt::display_prompt;
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::{get, set, Context};
use quench_runtime::{RootId, RootedError};

pub(super) fn recoverable_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let constructor = c.host_constructor_named(
        crate::host::shared_vm::operation!("replRecoverable"),
        "Recoverable",
    )?;
    let prototype = get(c, constructor, "prototype")?;
    let global = c.global_root()?;
    let syntax_error = get(c, global, "SyntaxError")?;
    let parent = get(c, syntax_error, "prototype")?;
    c.set_prototype_rooted(prototype, parent)?;
    c.set_prototype_rooted(constructor, syntax_error)?;
    remember(c, RECOVERABLE_CACHE, constructor)
}

pub(crate) fn recoverable(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let error = args.first().copied().unwrap_or_else(|| c.undefined());
    set(c, this, "err", error)?;
    Ok(this)
}

pub(super) fn is_recoverable(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    let Some(constructor) = cache(c, RECOVERABLE_CACHE) else {
        return Ok(false);
    };
    if !c.is_object_rooted(value)? {
        return Ok(false);
    }
    c.instance_of_rooted(value, constructor)
}

pub(super) fn get_recoverable_cause(
    c: &mut Context<'_>,
    error: RootId,
) -> Result<Option<RootId>, RootedError> {
    if !is_recoverable(c, error)? {
        return Ok(None);
    }
    get(c, error, "err").map(Some)
}

/// Node's REPL error report: the stack without the REPL's own frames, `Uncaught ` before
/// its first error line.
pub(super) fn report_error(
    c: &mut Context<'_>,
    server: RootId,
    shown: RootId,
    source: Option<&str>,
) -> Result<(), RootedError> {
    if c.is_object_rooted(shown)? {
        decorate_stack(c, shown, source)?;
    }
    let assigned = get(c, server, "underscoreErrAssigned")?;
    if !c.truthy_rooted(assigned)? {
        set(c, server, "lastError", shown)?;
    }
    let writer = get(c, server, "writer")?;
    let text = c.call_rooted(writer, server, &[shown])?;
    let text = c.to_string(text)?;
    write(c, server, &uncaught_report(&text))?;
    set_buffered(c, server, "")?;
    display_prompt(c, server, &[])?;
    Ok(())
}

/// The error's `stack` as the REPL shows it: without the REPL's frames, and with the
/// source arrow of a syntax error in REPL input.
fn decorate_stack(
    c: &mut Context<'_>,
    shown: RootId,
    source: Option<&str>,
) -> Result<(), RootedError> {
    let stack = get(c, shown, "stack")?;
    let Some(stack) = c.string_text(stack)? else {
        return Ok(());
    };
    let name = get(c, shown, "name")?;
    let syntax = c.string_text(name)?.as_deref() == Some("SyntaxError");
    let mut stack = repl_stack(&stack, syntax);
    if let Some(source) = source.filter(|_| syntax && !stack.contains("\n\n")) {
        stack = format!("{}{stack}", source_arrow(source));
    }
    let stack = c.string_rooted(&stack);
    let key = c.string_rooted("stack");
    install_members(
        c,
        shown,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[stack],
    )?;
    Ok(())
}

/// The text an error is written as: `Uncaught ` before its first error-class line, or
/// before the whole text when no line names an error class.
fn uncaught_report(text: &str) -> String {
    let text = if text.starts_with('[') && text.ends_with(']') {
        &text[1..text.len() - 1]
    } else {
        text
    };
    let lines = text.split_inclusive('\n').collect::<Vec<_>>();
    let mut matched = false;
    let mut report = String::new();
    for line in &lines {
        if !matched && is_error_line(line) {
            report.push_str("Uncaught ");
            matched = true;
        }
        report.push_str(line);
    }
    if !matched {
        report = format!(
            "Uncaught{}{text}",
            if lines.len() == 1 { " " } else { ":\n" }
        );
    }
    if !report.ends_with('\n') {
        report.push('\n');
    }
    report
}

/// Node's `decorateErrorStack` arrow for a syntax error in REPL input: the offending
/// source line and a caret under the column the compiler reports.
fn source_arrow(source: &str) -> String {
    // Source diagnostics cannot retain a compiler in an execution-only image.
    if quench_runtime::NATIVE_SUPPORT_IS_EXECUTION_ONLY {
        return String::new();
    }
    let request = quench_runtime::ExecutionRequest {
        source,
        name: RESOURCE_PREFIX,
        kind: quench_runtime::SourceKind::Script,
    };
    let Err(diagnostics) = quench_runtime::Engine::compile(request) else {
        return String::new();
    };
    let Some(offset) = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.is_syntax_error())
        .map(|diagnostic| diagnostic.offset() as usize)
    else {
        return String::new();
    };
    let offset = offset.min(source.len());
    let start = source[..offset]
        .rfind('\n')
        .map_or(0, |newline| newline + 1);
    let end = source[offset..]
        .find('\n')
        .map_or(source.len(), |newline| offset + newline);
    let padding = " ".repeat(source[start..offset].chars().count());
    format!("{}\n{padding}^\n\n", &source[start..end])
}

/// `^\[?([A-Z][a-z0-9_]*)*Error`: a line naming an error class.
fn is_error_line(line: &str) -> bool {
    let line = line.strip_prefix('[').unwrap_or(line);
    let word = line
        .split(|character: char| !character.is_ascii_alphanumeric() && character != '_')
        .next()
        .unwrap_or_default();
    word.ends_with("Error") && word.starts_with(|character: char| character.is_ascii_uppercase())
}

/// The prefix of a stack frame line.
const STACK_FRAME_PREFIX: &str = "at ";

/// The stack Node's REPL shows: no source-arrow header, and no frames from the REPL
/// line's own top level down (a SyntaxError keeps its arrow but shows no frames).
fn repl_stack(stack: &str, syntax: bool) -> String {
    let mut lines = stack.split('\n').collect::<Vec<_>>();
    let header_end = lines.iter().position(|line| line.is_empty());
    let has_header = lines
        .first()
        .is_some_and(|line| line.starts_with(RESOURCE_PREFIX) && line.contains(':'));
    if let (true, Some(end)) = (has_header, header_end) {
        if syntax {
            lines.remove(0);
        } else {
            lines.drain(..=end);
        }
    }
    let frames_end = lines
        .iter()
        .position(|line| {
            let frame = line.trim_start();
            frame.starts_with(STACK_FRAME_PREFIX)
                && (syntax || frame[STACK_FRAME_PREFIX.len()..].starts_with(RESOURCE_PREFIX))
        })
        .unwrap_or(lines.len());
    lines.truncate(frames_end);
    lines.join("\n")
}
