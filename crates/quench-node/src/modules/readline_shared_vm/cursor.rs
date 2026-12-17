//! The cursor commands: `cursorTo`, `moveCursor`, `clearLine` and `clearScreenDown`.

use super::{
    invalid_value, is_function, is_number, text, thrown, CLEAR_LINE, CLEAR_SCREEN_DOWN,
    CLEAR_TO_LINE_BEGINNING, CLEAR_TO_LINE_END,
};
use crate::modules::js::{
    arg, call_method, first_args, is_nullish, is_undefined, number_option, Context, Outcome,
};
use crate::modules::node_errors_shared_vm;
use crate::modules::stream_shared_vm::next_tick;
use crate::modules::util_shared_vm::validate_function;
use quench_runtime::{RootId, RootedError};

/// Arguments of `cursorTo(stream, x, y, callback)`.
const CURSOR_TO_ARGS: usize = 4;
/// Arguments of `moveCursor(stream, dx, dy, callback)`.
const MOVE_CURSOR_ARGS: usize = 4;
/// Arguments of `clearLine(stream, dir, callback)`.
const CLEAR_LINE_ARGS: usize = 3;

/// Reports a no-op command: `process.nextTick(callback, null)` and `true`.
fn no_command(c: &mut Context<'_>, callback: RootId) -> Outcome {
    if is_function(c, callback) {
        let null = c.null();
        next_tick(c, callback, &[null])?;
    }
    Ok(c.boolean(true))
}

fn write_command(c: &mut Context<'_>, stream: RootId, data: &str, callback: RootId) -> Outcome {
    let data = text(c, data);
    call_method(c, stream, "write", &[data, callback])
}

fn optional_callback(c: &mut Context<'_>, callback: RootId) -> Result<(), RootedError> {
    if is_undefined(c, callback) {
        Ok(())
    } else {
        validate_function(c, callback, "callback")
    }
}

/// The integer text a CSI parameter prints, as JavaScript prints a number.
pub(super) fn parameter(c: &mut Context<'_>, value: f64) -> Result<String, RootedError> {
    let value = c.number(value);
    c.to_string(value)
}

/// The sequence that moves the cursor by `dx` columns and `dy` rows; a zero delta writes nothing.
pub(super) fn movement_text(c: &mut Context<'_>, dx: f64, dy: f64) -> Result<String, RootedError> {
    let mut data = String::new();
    for (delta, backward, forward) in [(dx, 'D', 'C'), (dy, 'A', 'B')] {
        if delta < 0.0 {
            data.push_str(&format!("\x1b[{}{backward}", parameter(c, -delta)?));
        } else if delta > 0.0 {
            data.push_str(&format!("\x1b[{}{forward}", parameter(c, delta)?));
        }
    }
    Ok(data)
}

/// `ERR_INVALID_CURSOR_POS`: a row given without its column.
fn missing_column(c: &mut Context<'_>) -> RootedError {
    let built = c
        .type_error_rooted("Cannot set cursor row without setting its column")
        .and_then(|error| {
            node_errors_shared_vm::decorate_type_error(
                c,
                error,
                crate::modules::codes::INVALID_CURSOR_POS,
            )?;
            Ok(error)
        });
    thrown(c, built)
}

/// The sequence that moves to a 0-based column, and to a 0-based row when one is given.
fn position_text(
    c: &mut Context<'_>,
    column: f64,
    row: Option<f64>,
) -> Result<String, RootedError> {
    let column = parameter(c, column + 1.0)?;
    match row {
        Some(row) => Ok(format!("\x1b[{};{column}H", parameter(c, row + 1.0)?)),
        None => Ok(format!("\x1b[{column}G")),
    }
}

/// `cursorTo(stream, x[, y][, callback])`.
pub(crate) fn cursor_to(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stream, x, mut y, mut callback] = first_args::<CURSOR_TO_ARGS>(c, args);
    optional_callback(c, callback)?;
    if is_function(c, y) {
        callback = y;
        y = c.undefined();
    }
    for (value, name) in [(x, "x"), (y, "y")] {
        if number_option(c, value).is_some_and(f64::is_nan) {
            return Err(invalid_value(c, value, name));
        }
    }
    if is_nullish(c, stream) || (!is_number(c, x) && !is_number(c, y)) {
        return no_command(c, callback);
    }
    let Some(column) = number_option(c, x) else {
        return Err(missing_column(c));
    };
    let data = position_text(c, column, number_option(c, y))?;
    write_command(c, stream, &data, callback)
}

/// `moveCursor(stream, dx, dy[, callback])`.
pub(crate) fn move_cursor(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stream, dx, dy, callback] = first_args::<MOVE_CURSOR_ARGS>(c, args);
    optional_callback(c, callback)?;
    if is_nullish(c, stream) || !(c.truthy_rooted(dx)? || c.truthy_rooted(dy)?) {
        return no_command(c, callback);
    }
    let dx = c.to_number(dx)?;
    let dy = c.to_number(dy)?;
    let data = movement_text(c, dx, dy)?;
    write_command(c, stream, &data, callback)
}

/// `clearLine(stream, dir[, callback])`.
pub(crate) fn clear_line(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stream, direction, callback] = first_args::<CLEAR_LINE_ARGS>(c, args);
    optional_callback(c, callback)?;
    if is_nullish(c, stream) {
        return no_command(c, callback);
    }
    let direction = c.to_number(direction)?;
    let data = if direction < 0.0 {
        CLEAR_TO_LINE_BEGINNING
    } else if direction > 0.0 {
        CLEAR_TO_LINE_END
    } else {
        CLEAR_LINE
    };
    write_command(c, stream, data, callback)
}

/// `clearScreenDown(stream[, callback])`.
pub(crate) fn clear_screen_down(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (stream, callback) = (arg(c, args, 0), arg(c, args, 1));
    optional_callback(c, callback)?;
    if is_nullish(c, stream) {
        return no_command(c, callback);
    }
    write_command(c, stream, CLEAR_SCREEN_DOWN, callback)
}

pub(super) fn command(
    c: &mut Context<'_>,
    operation: fn(&mut Context<'_>, RootId, &[RootId]) -> Outcome,
    args: &[RootId],
) -> Result<(), RootedError> {
    let undefined = c.undefined();
    operation(c, undefined, args).map(drop)
}
