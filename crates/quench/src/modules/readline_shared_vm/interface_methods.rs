//! The `Interface.prototype` methods for the prompt, the line, the cursor and the lifecycle.

use super::code_units::{WIDE_COLUMNS, char_length_at, character_width};
use super::cursor::{clear_screen_down, command, cursor_to, move_cursor};
use super::keypress::truthy_slot;
use super::slot::Slot;
use super::{
    TAB, call_slot, invalid_type, is_function, member_units, text, units_of, use_after_close,
};
use crate::modules::js::{
    Context, Outcome, arg, call_method, get, get_slot, is_nullish, is_string, put_slot,
};
use crate::modules::stream_shared_vm::{emit, number, put_bool, put_number, truthy_member};
use quench_runtime::units::LINE_FEED;
use quench_runtime::{RootId, RootedError};

/// The `columns` getter: the output's, or `Infinity`.
pub(crate) fn columns(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let output = get(c, this, "output")?;
    if !is_nullish(c, output) {
        let columns = get(c, output, "columns")?;
        if c.truthy_rooted(columns)? {
            return Ok(columns);
        }
    }
    Ok(c.number(f64::INFINITY))
}

pub(crate) fn set_prompt(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let prompt = arg(c, args, 0);
    put_slot(c, this, Slot::Prompt, prompt)?;
    Ok(c.undefined())
}

pub(crate) fn get_prompt(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    get_slot(c, this, Slot::Prompt)
}

/// `[kSetRawMode](mode)`: the input's previous raw mode.
pub(crate) fn set_raw_mode(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let mode = arg(c, args, 0);
    let input = get(c, this, "input")?;
    let was = get(c, input, "isRaw")?;
    let set = get(c, input, "setRawMode")?;
    if is_function(c, set) {
        c.call_rooted(set, input, &[mode])?;
    }
    Ok(was)
}

fn dumb_terminal(c: &mut Context<'_>) -> Result<bool, RootedError> {
    // A build-time run asks it as a question, while process.env is this process's unread.
    if crate::aot::prefix::armed() && crate::aot::prefix::environment_unread(c)? {
        let question = crate::aot::prefix::Question::Environment("TERM".into(), "dumb".into());
        return crate::aot::prefix::answer(question).ok_or_else(|| crate::aot::prefix::stop(c));
    }
    let global = c.global_root()?;
    let process = get(c, global, "process")?;
    let env = get(c, process, "env")?;
    let term = get(c, env, "TERM")?;
    Ok(c.string_text(term)?.as_deref() == Some("dumb"))
}

/// `prompt(preserveCursor)`.
pub(crate) fn prompt(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let preserve = arg(c, args, 0);
    if truthy_member(c, this, "paused")? {
        call_method(c, this, "resume", &[])?;
    }
    if truthy_member(c, this, "terminal")? && !dumb_terminal(c)? {
        if !c.truthy_rooted(preserve)? {
            put_number(c, this, "cursor", 0.0)?;
        }
        call_slot(c, this, Slot::RefreshLine, &[])?;
    } else {
        let prompt = get_slot(c, this, Slot::Prompt)?;
        call_slot(c, this, Slot::WriteToOutput, &[prompt])?;
    }
    Ok(c.undefined())
}

/// `[kQuestion](query, cb)`.
pub(crate) fn question_internal(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (query, callback) = (arg(c, args, 0), arg(c, args, 1));
    if truthy_member(c, this, "closed")? {
        return Err(use_after_close(c));
    }
    if !truthy_slot(c, this, Slot::QuestionCallback)? {
        let prompt = get_slot(c, this, Slot::Prompt)?;
        put_slot(c, this, Slot::OldPrompt, prompt)?;
        call_method(c, this, "setPrompt", &[query])?;
        put_slot(c, this, Slot::QuestionCallback, callback)?;
    }
    call_method(c, this, "prompt", &[])?;
    Ok(c.undefined())
}

/// `[kOnLine](line)`: answer the pending question, else emit `line`.
pub(crate) fn on_line(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let line = arg(c, args, 0);
    let callback = get_slot(c, this, Slot::QuestionCallback)?;
    if c.truthy_rooted(callback)? {
        let null = c.null();
        put_slot(c, this, Slot::QuestionCallback, null)?;
        let old = get_slot(c, this, Slot::OldPrompt)?;
        call_method(c, this, "setPrompt", &[old])?;
        let undefined = c.undefined();
        c.call_rooted(callback, undefined, &[line])?;
    } else {
        emit(c, this, "line", &[line])?;
    }
    Ok(c.undefined())
}

/// `[kQuestionCancel]()`.
pub(crate) fn question_cancel(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    if truthy_slot(c, this, Slot::QuestionCallback)? {
        let null = c.null();
        put_slot(c, this, Slot::QuestionCallback, null)?;
        let old = get_slot(c, this, Slot::OldPrompt)?;
        call_method(c, this, "setPrompt", &[old])?;
        call_method(c, this, "clearLine", &[])?;
    }
    Ok(c.undefined())
}

/// `[kWriteToOutput](stringToWrite)`.
pub(crate) fn write_to_output(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 0);
    if !is_string(c, value) {
        return Err(invalid_type(c, value, "stringToWrite", "of type string"));
    }
    let output = get(c, this, "output")?;
    if !is_nullish(c, output) {
        call_method(c, output, "write", &[value])?;
    }
    Ok(c.undefined())
}

/// `{ cols, rows }`.
pub(super) fn position(c: &mut Context<'_>, columns: f64, rows: f64) -> Outcome {
    let object = c.object_rooted()?;
    put_number(c, object, "cols", columns)?;
    put_number(c, object, "rows", rows)?;
    Ok(object)
}

/// `[kGetDisplayPos](str)`: where the last character of `str` lands.
pub(crate) fn get_display_pos(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 0);
    let units = units_of(c, value)?;
    let units = crate::modules::util_strip::strip_vt_control_units(&units);
    let columns = number(c, this, "columns")?;
    let tab_size = number(c, this, "tabSize")?;
    let (offset, rows) = advance_display(&units, columns, tab_size);
    let cols = offset % columns;
    position(c, cols, rows + (offset - cols) / columns)
}

/// Walks the characters of `units` from column 0: the offset after the last one, and the
/// rows the line feeds in it completed.
fn advance_display(units: &[u16], columns: f64, tab_size: f64) -> (f64, f64) {
    let mut offset = 0.0_f64;
    let mut rows = 0.0_f64;
    let mut index = 0;
    while index < units.len() {
        let length = char_length_at(units, index);
        let character = &units[index..(index + length).min(units.len())];
        index += length;
        if character == [LINE_FEED] {
            let wrapped = (offset / columns).ceil();
            rows += if wrapped == 0.0 || wrapped.is_nan() {
                1.0
            } else {
                wrapped
            };
            offset = 0.0;
        } else if character == [TAB] {
            offset += tab_size - (offset % tab_size);
        } else {
            offset += character_columns(character, offset, columns);
        }
    }
    (offset, rows)
}

/// The columns a character adds at `offset`: a full-width one that would straddle the end
/// of the row starts on the next row first.
fn character_columns(character: &[u16], offset: f64, columns: f64) -> f64 {
    let width = character_width(character);
    if width <= 1 {
        return f64::from(width);
    }
    let wrap = if (offset + 1.0) % columns == 0.0 {
        1.0
    } else {
        0.0
    };
    wrap + f64::from(WIDE_COLUMNS)
}

/// `getCursorPos()`.
pub(crate) fn get_cursor_pos(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let prompt = get_slot(c, this, Slot::Prompt)?;
    let mut units = units_of(c, prompt)?;
    let line = member_units(c, this, "line")?;
    let cursor = (number(c, this, "cursor")?.max(0.0) as usize).min(line.len());
    units.extend_from_slice(&line[..cursor]);
    let before = c.string_units_rooted(&units);
    call_slot(c, this, Slot::GetDisplayPos, &[before])
}

pub(super) fn cursor_position(
    c: &mut Context<'_>,
    this: RootId,
) -> Result<(f64, f64), RootedError> {
    let position = call_method(c, this, "getCursorPos", &[])?;
    Ok((number(c, position, "cols")?, number(c, position, "rows")?))
}

/// `[kRefreshLine]()`: redraw the prompt and line, then put the cursor back.
pub(crate) fn refresh_line(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let prompt = get_slot(c, this, Slot::Prompt)?;
    let mut units = units_of(c, prompt)?;
    units.extend(member_units(c, this, "line")?);
    let line = c.string_units_rooted(&units);
    let display = call_slot(c, this, Slot::GetDisplayPos, &[line])?;
    let line_columns = number(c, display, "cols")?;
    let line_rows = number(c, display, "rows")?;
    let (cursor_columns, cursor_rows) = cursor_position(c, this)?;
    let output = get(c, this, "output")?;
    let previous = get(c, this, "prevRows")?;
    let previous = if c.truthy_rooted(previous)? {
        c.to_number(previous)?
    } else {
        0.0
    };
    let zero = c.number(0.0);
    if previous > 0.0 {
        let up = c.number(-previous);
        command(c, move_cursor, &[output, zero, up])?;
    }
    command(c, cursor_to, &[output, zero])?;
    command(c, clear_screen_down, &[output])?;
    call_slot(c, this, Slot::WriteToOutput, &[line])?;
    if line_columns == 0.0 {
        let space = text(c, " ");
        call_slot(c, this, Slot::WriteToOutput, &[space])?;
    }
    let column = c.number(cursor_columns);
    command(c, cursor_to, &[output, column])?;
    let difference = line_rows - cursor_rows;
    if difference > 0.0 {
        let up = c.number(-difference);
        command(c, move_cursor, &[output, zero, up])?;
    }
    put_number(c, this, "prevRows", cursor_rows)?;
    Ok(c.undefined())
}

/// `close()`.
pub(crate) fn close(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    if truthy_member(c, this, "closed")? {
        return Ok(c.undefined());
    }
    call_method(c, this, "pause", &[])?;
    if truthy_member(c, this, "terminal")? {
        let no = c.boolean(false);
        call_slot(c, this, Slot::SetRawMode, &[no])?;
    }
    put_bool(c, this, "closed", true)?;
    emit(c, this, "close", &[])?;
    Ok(c.undefined())
}

/// `pause()`.
pub(crate) fn pause(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    if truthy_member(c, this, "paused")? {
        return Ok(c.undefined());
    }
    let input = get(c, this, "input")?;
    call_method(c, input, "pause", &[])?;
    put_bool(c, this, "paused", true)?;
    emit(c, this, "pause", &[])?;
    Ok(this)
}

/// `resume()`.
pub(crate) fn resume(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    if !truthy_member(c, this, "paused")? {
        return Ok(c.undefined());
    }
    let input = get(c, this, "input")?;
    call_method(c, input, "resume", &[])?;
    put_bool(c, this, "paused", false)?;
    emit(c, this, "resume", &[])?;
    Ok(this)
}

/// `write(d, key)`.
pub(crate) fn write(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (data, key) = (arg(c, args, 0), arg(c, args, 1));
    if truthy_member(c, this, "paused")? {
        call_method(c, this, "resume", &[])?;
    }
    if truthy_member(c, this, "terminal")? {
        call_slot(c, this, Slot::TtyWrite, &[data, key])?;
    } else {
        call_slot(c, this, Slot::NormalWrite, &[data])?;
    }
    Ok(c.undefined())
}

/// `[Symbol.dispose]()`.
pub(crate) fn dispose(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    call_method(c, this, "close", &[])?;
    Ok(c.undefined())
}
