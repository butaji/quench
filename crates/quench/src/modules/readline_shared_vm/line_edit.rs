//! Editing the line: input splitting, insertion, deletion and the cursor moves.

use super::code_units::{char_length_at, char_length_left, decode_chunk};
use super::cursor::{command, move_cursor};
use super::interface_methods::cursor_position;
use super::slot::Slot;
use super::{call_slot, member_units, now, put_units, text, units_of};
use crate::modules::js::number_option;
use crate::modules::js::{
    arg, call_method, get, get_slot, is_undefined, put, put_slot, Context, Outcome,
};
use crate::modules::readline_rules;
use crate::modules::stream_shared_vm::{number, put_number, truthy_member};
use quench_runtime::units::{CARRIAGE_RETURN, LINE_FEED};
use quench_runtime::{RootId, RootedError};

/// `[kNormalWrite](b)`: split decoded input into lines; keep the unfinished rest.
pub(crate) fn normal_write(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let chunk = arg(c, args, 0);
    if is_undefined(c, chunk) {
        return Ok(c.undefined());
    }
    let decoder = get_slot(c, this, Slot::Decoder)?;
    let mut string = decode_chunk(c, decoder, chunk)?;
    drop_crlf_feed(c, this, &mut string)?;
    let buffered = get_slot(c, this, Slot::LineBuffer)?;
    if readline_rules::line_ending(&string, 0, LINE_FEED, CARRIAGE_RETURN).is_some() {
        emit_lines(c, this, string, buffered)?;
    } else if !string.is_empty() {
        buffer_partial(c, this, &string, buffered)?;
    }
    Ok(c.undefined())
}

/// A `\n` that completes a `\r\n` pair within `crlfDelay` is dropped from the chunk.
fn drop_crlf_feed(
    c: &mut Context<'_>,
    this: RootId,
    string: &mut Vec<u16>,
) -> Result<(), RootedError> {
    let saw_return = saw_return_at(c, this)?;
    if saw_return != 0.0 && now() - saw_return <= number(c, this, "crlfDelay")? {
        if string.first() == Some(&LINE_FEED) {
            string.remove(0);
        }
        let zero = c.number(0.0);
        put_slot(c, this, Slot::SawReturnAt, zero)?;
    }
    Ok(())
}

/// A chunk with a line ending: the buffered text joins it, each complete line is emitted and
/// the unfinished rest is buffered again.
fn emit_lines(
    c: &mut Context<'_>,
    this: RootId,
    mut string: Vec<u16>,
    buffered: RootId,
) -> Result<(), RootedError> {
    if c.truthy_rooted(buffered)? {
        let mut joined = units_of(c, buffered)?;
        joined.extend_from_slice(&string);
        string = joined;
        let null = c.null();
        put_slot(c, this, Slot::LineBuffer, null)?;
    }
    let saw = if string.last() == Some(&CARRIAGE_RETURN) {
        now()
    } else {
        0.0
    };
    let saw = c.number(saw);
    put_slot(c, this, Slot::SawReturnAt, saw)?;
    let mut lines = Vec::new();
    let mut start = 0;
    while let Some((end, next)) =
        readline_rules::line_ending(&string, start, LINE_FEED, CARRIAGE_RETURN)
    {
        lines.push(start..end);
        start = next;
    }
    let rest = c.string_units_rooted(&string[start..]);
    put_slot(c, this, Slot::LineBuffer, rest)?;
    for range in lines {
        let line = c.string_units_rooted(&string[range]);
        call_slot(c, this, Slot::OnLine, &[line])?;
    }
    Ok(())
}

/// A chunk without a line ending is appended to the buffered text.
fn buffer_partial(
    c: &mut Context<'_>,
    this: RootId,
    string: &[u16],
    buffered: RootId,
) -> Result<(), RootedError> {
    let mut joined = if c.truthy_rooted(buffered)? {
        units_of(c, buffered)?
    } else {
        Vec::new()
    };
    joined.extend_from_slice(string);
    let joined = c.string_units_rooted(&joined);
    put_slot(c, this, Slot::LineBuffer, joined)
}

/// When the last `\r` arrived, or `0`.
pub(super) fn saw_return_at(c: &mut Context<'_>, this: RootId) -> Result<f64, RootedError> {
    let value = get_slot(c, this, Slot::SawReturnAt)?;
    Ok(number_option(c, value).unwrap_or(0.0))
}

pub(super) fn line_and_cursor(
    c: &mut Context<'_>,
    this: RootId,
) -> Result<(Vec<u16>, usize), RootedError> {
    let line = member_units(c, this, "line")?;
    let cursor = (number(c, this, "cursor")?.max(0.0) as usize).min(line.len());
    Ok((line, cursor))
}

/// `[kInsertString](c)`: while a keypress chunk is still being decoded
/// (`isCompletionEnabled` false) the text is echoed as typed.
pub(crate) fn insert_string(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let inserted = arg(c, args, 0);
    let inserted = units_of(c, inserted)?;
    let (mut line, cursor) = line_and_cursor(c, this)?;
    if !truthy_member(c, this, "isCompletionEnabled")? {
        line.splice(cursor..cursor, inserted.iter().copied());
        put_units(c, this, "line", &line)?;
        put_number(c, this, "cursor", (cursor + inserted.len()) as f64)?;
        let value = c.string_units_rooted(&inserted);
        call_slot(c, this, Slot::WriteToOutput, &[value])?;
        return Ok(c.undefined());
    }
    if cursor < line.len() {
        line.splice(cursor..cursor, inserted.iter().copied());
        put_units(c, this, "line", &line)?;
        put_number(c, this, "cursor", (cursor + inserted.len()) as f64)?;
        call_slot(c, this, Slot::RefreshLine, &[])?;
    } else {
        let (_, old_rows) = cursor_position(c, this)?;
        line.extend_from_slice(&inserted);
        put_units(c, this, "line", &line)?;
        put_number(c, this, "cursor", (cursor + inserted.len()) as f64)?;
        let (_, new_rows) = cursor_position(c, this)?;
        if old_rows < new_rows {
            call_slot(c, this, Slot::RefreshLine, &[])?;
        } else {
            let value = c.string_units_rooted(&inserted);
            call_slot(c, this, Slot::WriteToOutput, &[value])?;
        }
    }
    Ok(c.undefined())
}

fn edit_line(c: &mut Context<'_>, this: RootId, line: &[u16], cursor: usize) -> Outcome {
    put_units(c, this, "line", line)?;
    put_number(c, this, "cursor", cursor as f64)?;
    call_slot(c, this, Slot::RefreshLine, &[])
}

pub(crate) fn delete_left(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let (mut line, cursor) = line_and_cursor(c, this)?;
    if cursor > 0 && !line.is_empty() {
        let size = char_length_left(&line, cursor);
        line.drain(cursor - size..cursor);
        edit_line(c, this, &line, cursor - size)?;
    }
    Ok(c.undefined())
}

pub(crate) fn delete_right(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let (mut line, cursor) = line_and_cursor(c, this)?;
    if cursor < line.len() {
        let size = char_length_at(&line, cursor);
        line.drain(cursor..(cursor + size).min(line.len()));
        edit_line(c, this, &line, cursor)?;
    }
    Ok(c.undefined())
}

pub(crate) fn delete_line_left(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let (line, cursor) = line_and_cursor(c, this)?;
    edit_line(c, this, &line[cursor..], 0)?;
    Ok(c.undefined())
}

pub(crate) fn delete_line_right(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let (line, cursor) = line_and_cursor(c, this)?;
    edit_line(c, this, &line[..cursor], cursor)?;
    Ok(c.undefined())
}

/// `clearLine()`: end the line on the output and start an empty one.
pub(crate) fn clear_current_line(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let end = c.number(f64::INFINITY);
    call_slot(c, this, Slot::MoveCursor, &[end])?;
    let newline = text(c, "\r\n");
    call_slot(c, this, Slot::WriteToOutput, &[newline])?;
    let empty = text(c, "");
    put(c, this, "line", empty)?;
    put_number(c, this, "cursor", 0.0)?;
    put_number(c, this, "prevRows", 0.0)?;
    Ok(c.undefined())
}

/// `[kLine]()`.
pub(crate) fn line(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let line = call_slot(c, this, Slot::AddHistory, &[])?;
    for which in [Slot::UndoStack, Slot::RedoStack] {
        let stack = c.array_rooted(&[])?;
        put_slot(c, this, which, stack)?;
    }
    call_method(c, this, "clearLine", &[])?;
    call_slot(c, this, Slot::OnLine, &[line])?;
    Ok(c.undefined())
}

/// `[kMoveCursor](dx)`.
pub(crate) fn move_cursor_by(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let delta = arg(c, args, 0);
    let delta = c.to_number(delta)?;
    if delta == 0.0 {
        return Ok(c.undefined());
    }
    let (old_columns, old_rows) = cursor_position(c, this)?;
    let length = member_units(c, this, "line")?.len() as f64;
    let cursor = (number(c, this, "cursor")? + delta).clamp(0.0, length);
    put_number(c, this, "cursor", cursor)?;
    let (new_columns, new_rows) = cursor_position(c, this)?;
    if old_rows == new_rows {
        let output = get(c, this, "output")?;
        let difference = c.number(new_columns - old_columns);
        let zero = c.number(0.0);
        command(c, move_cursor, &[output, difference, zero])?;
    } else {
        call_slot(c, this, Slot::RefreshLine, &[])?;
    }
    Ok(c.undefined())
}
