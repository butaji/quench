//! The terminal key handler `[kTtyWrite]`: what each decoded key does to the line.

use super::code_units::{char_length_at, char_length_left};
use super::cursor::{clear_screen_down, command, cursor_to};
use super::line_edit::{line_and_cursor, saw_return_at};
use super::slot::Slot;
use super::{call_slot, now, units_of, NO_HISTORY_ENTRY};
use crate::modules::js::{
    arg, call_method, get, get_slot, is_null, is_nullish, is_string, put_slot, Context, Outcome,
};
use crate::modules::node_errors_shared_vm::{abort_error, AbortLayout};
use crate::modules::readline_rules;
use crate::modules::stream_shared_vm::{emit, listener_count, number, put_number, truthy_member};
use quench_runtime::units::{CARRIAGE_RETURN, LINE_FEED};
use quench_runtime::{RootId, RootedError};

fn key_text(c: &mut Context<'_>, key: RootId, name: &str) -> Result<Option<String>, RootedError> {
    let value = get(c, key, name)?;
    c.string_text(value)
}

/// `[kTtyWrite](s, key)`: edit the line as the key asks.
pub(crate) fn tty_write(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (s, key) = (arg(c, args, 0), arg(c, args, 1));
    let key = if c.truthy_rooted(key)? {
        key
    } else {
        c.object_rooted()?
    };
    put_slot(c, this, Slot::PreviousKey, key)?;
    let name = key_text(c, key, "name")?;
    let name = name.as_deref();
    let ctrl = truthy_member(c, key, "ctrl")?;
    let meta = truthy_member(c, key, "meta")?;
    let shift = truthy_member(c, key, "shift")?;
    update_history_search(c, this, name, !ctrl && !meta && !shift)?;
    if name == Some("escape") {
        return Ok(c.undefined());
    }
    if ctrl && shift {
        ctrl_shift_key(c, this, name)?;
    } else if ctrl {
        ctrl_key(c, this, name)?;
    } else if !meta {
        plain_key(c, this, s, name)?;
    }
    Ok(c.undefined())
}

/// Starts a substring search on an unmodified up or down key, and ends it on any other key.
fn update_history_search(
    c: &mut Context<'_>,
    this: RootId,
    name: Option<&str>,
    unmodified: bool,
) -> Result<(), RootedError> {
    let search = get_slot(c, this, Slot::SubstringSearch)?;
    if matches!(name, Some("up" | "down")) && unmodified {
        if is_null(c, search) {
            let (line, cursor) = line_and_cursor(c, this)?;
            let prefix = c.string_units_rooted(&line[..cursor]);
            put_slot(c, this, Slot::SubstringSearch, prefix)?;
        }
    } else if !is_null(c, search) {
        let null = c.null();
        put_slot(c, this, Slot::SubstringSearch, null)?;
        let history = get(c, this, "history")?;
        if number(c, history, "length")? == number(c, this, "historyIndex")? {
            put_number(c, this, "historyIndex", NO_HISTORY_ENTRY)?;
        }
    }
    Ok(())
}

/// Runs a slot method with no arguments, discarding its result.
fn invoke(c: &mut Context<'_>, this: RootId, which: Slot) -> Result<(), RootedError> {
    call_slot(c, this, which, &[]).map(drop)
}

/// Moves the cursor past the start (`sign` -1) or the end (`sign` 1) of the line.
fn move_to_edge(c: &mut Context<'_>, this: RootId, sign: f64) -> Result<(), RootedError> {
    let delta = c.number(sign * f64::INFINITY);
    call_slot(c, this, Slot::MoveCursor, &[delta]).map(drop)
}

fn ctrl_shift_key(
    c: &mut Context<'_>,
    this: RootId,
    name: Option<&str>,
) -> Result<(), RootedError> {
    match name {
        Some("backspace") => invoke(c, this, Slot::DeleteLineLeft),
        Some("delete") => invoke(c, this, Slot::DeleteLineRight),
        _ => Ok(()),
    }
}

fn ctrl_key(c: &mut Context<'_>, this: RootId, name: Option<&str>) -> Result<(), RootedError> {
    match name {
        Some("c") => interrupt(c, this),
        Some("d") => end_of_input(c, this),
        Some("l") => clear_screen(c, this),
        _ => ctrl_edit(c, this, name),
    }
}

/// Ctrl+C: emit `SIGINT` when anyone listens for it, otherwise close and abort the question.
fn interrupt(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    if listener_count(c, this, "SIGINT")? > 0.0 {
        emit(c, this, "SIGINT", &[])?;
    } else {
        call_method(c, this, "close", &[])?;
        reject_question(c, this, "Aborted with Ctrl+C")?;
    }
    Ok(())
}

/// Ctrl+D: close and abort the question on an empty line, otherwise delete the next character.
fn end_of_input(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let (line, cursor) = line_and_cursor(c, this)?;
    if cursor == 0 && line.is_empty() {
        call_method(c, this, "close", &[])?;
        reject_question(c, this, "Aborted with Ctrl+D")?;
    } else if cursor < line.len() {
        invoke(c, this, Slot::DeleteRight)?;
    }
    Ok(())
}

/// Ctrl+L: clear the screen and redraw the line at the top.
fn clear_screen(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let output = get(c, this, "output")?;
    let zero = c.number(0.0);
    command(c, cursor_to, &[output, zero, zero])?;
    command(c, clear_screen_down, &[output])?;
    invoke(c, this, Slot::RefreshLine)
}

fn ctrl_edit(c: &mut Context<'_>, this: RootId, name: Option<&str>) -> Result<(), RootedError> {
    match name {
        Some("h") => invoke(c, this, Slot::DeleteLeft),
        Some("u") => invoke(c, this, Slot::DeleteLineLeft),
        Some("k") => invoke(c, this, Slot::DeleteLineRight),
        Some("a") => move_to_edge(c, this, -1.0),
        Some("e") => move_to_edge(c, this, 1.0),
        Some("b") => step_cursor(c, this, false),
        Some("f") => step_cursor(c, this, true),
        _ => ctrl_history(c, this, name),
    }
}

fn ctrl_history(c: &mut Context<'_>, this: RootId, name: Option<&str>) -> Result<(), RootedError> {
    let which = match name {
        Some("n") => Slot::HistoryNext,
        Some("p") => Slot::HistoryPrev,
        _ => return Ok(()),
    };
    invoke(c, this, which)
}

/// A key without modifiers, or with only Shift: line endings, editing and navigation.
fn plain_key(
    c: &mut Context<'_>,
    this: RootId,
    s: RootId,
    name: Option<&str>,
) -> Result<(), RootedError> {
    let saw = saw_return_at(c, this)?;
    if saw != 0.0 && name != Some("enter") {
        let zero = c.number(0.0);
        put_slot(c, this, Slot::SawReturnAt, zero)?;
    }
    match name {
        Some("return") => return_key(c, this),
        Some("enter") => enter_key(c, this),
        _ => edit_key(c, this, s, name),
    }
}

/// `return`: the line ends, and a `\n` right after it is remembered as part of the same line.
fn return_key(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let at = c.number(now());
    put_slot(c, this, Slot::SawReturnAt, at)?;
    invoke(c, this, Slot::Line)
}

/// `enter`: the line ends unless it completes a `\r\n` pair seen within `crlfDelay`.
fn enter_key(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let saw = saw_return_at(c, this)?;
    if saw == 0.0 || now() - saw > number(c, this, "crlfDelay")? {
        invoke(c, this, Slot::Line)?;
    }
    let zero = c.number(0.0);
    put_slot(c, this, Slot::SawReturnAt, zero)
}

fn edit_key(
    c: &mut Context<'_>,
    this: RootId,
    s: RootId,
    name: Option<&str>,
) -> Result<(), RootedError> {
    match name {
        Some("backspace") => invoke(c, this, Slot::DeleteLeft),
        Some("delete") => invoke(c, this, Slot::DeleteRight),
        Some("left") => step_cursor(c, this, false),
        Some("right") => step_cursor(c, this, true),
        Some("home") => move_to_edge(c, this, -1.0),
        Some("end") => move_to_edge(c, this, 1.0),
        Some("up") => invoke(c, this, Slot::HistoryPrev),
        Some("down") => invoke(c, this, Slot::HistoryNext),
        _ => insert_lines(c, this, s),
    }
}

fn step_cursor(c: &mut Context<'_>, this: RootId, forward: bool) -> Result<(), RootedError> {
    let (line, cursor) = line_and_cursor(c, this)?;
    let delta = if forward {
        char_length_at(&line, cursor) as f64
    } else {
        -(char_length_left(&line, cursor) as f64)
    };
    let delta = c.number(delta);
    call_slot(c, this, Slot::MoveCursor, &[delta]).map(drop)
}

/// Insert typed text, ending a line at each line ending in it.
fn insert_lines(c: &mut Context<'_>, this: RootId, s: RootId) -> Result<(), RootedError> {
    if !is_string(c, s) {
        return Ok(());
    }
    let units = units_of(c, s)?;
    if units.is_empty() {
        return Ok(());
    }
    let mut start = 0;
    while let Some((end, next)) =
        readline_rules::line_ending(&units, start, LINE_FEED, CARRIAGE_RETURN)
    {
        let part = c.string_units_rooted(&units[start..end]);
        call_slot(c, this, Slot::InsertString, &[part])?;
        invoke(c, this, Slot::Line)?;
        start = next;
    }
    let rest = c.string_units_rooted(&units[start..]);
    call_slot(c, this, Slot::InsertString, &[rest]).map(drop)
}

/// `this[kQuestionReject]?.(new AbortError(message))`.
fn reject_question(c: &mut Context<'_>, this: RootId, message: &str) -> Result<(), RootedError> {
    let reject = get_slot(c, this, Slot::QuestionReject)?;
    if !is_nullish(c, reject) {
        let error = abort_error(c, message, AbortLayout::CodeName, None, None)?;
        let undefined = c.undefined();
        c.call_rooted(reject, undefined, &[error])?;
    }
    Ok(())
}
