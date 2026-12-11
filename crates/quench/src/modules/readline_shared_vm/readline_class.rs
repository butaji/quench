//! The `readline/promises` `Readline` class: queued and auto-committed cursor commands.

use super::cursor::{movement_text, parameter};
use super::{
    CLEAR_LINE, CLEAR_SCREEN_DOWN, CLEAR_TO_LINE_BEGINNING, CLEAR_TO_LINE_END, invalid_type,
    is_function, text, thrown, units_of,
};
use crate::modules::js::{
    Context, Outcome, arg, call_method, closure, get, is_undefined, node_state,
};
use crate::modules::stream_shared_vm::truthy_member;
use quench_runtime::{RootId, RootedError};

/// `new Readline(stream, { autoCommit })`.
pub(crate) fn readline_constructor(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (stream, options) = (arg(c, args, 0), arg(c, args, 1));
    if c.new_target_rooted().is_none() {
        let built =
            c.type_error_rooted("Class constructor Readline cannot be invoked without 'new'");
        return Err(thrown(c, built));
    }
    let writable = if c.is_object_rooted(stream)? {
        get(c, stream, "write")?
    } else {
        c.undefined()
    };
    if !is_function(c, writable) {
        return Err(invalid_type(c, stream, "stream", "an instance of Writable"));
    }
    put_slot_named(c, this, "#stream", stream)?;
    let auto = if c.is_object_rooted(options)? {
        truthy_member(c, options, "autoCommit")?
    } else {
        false
    };
    put_bool_named(c, this, "#autoCommit", auto)?;
    let todo = c.array_rooted(&[])?;
    put_slot_named(c, this, "#todo", todo)?;
    Ok(c.undefined())
}

fn private_key(c: &mut Context<'_>, name: &'static str) -> Outcome {
    let cache = format!("\0readline:{name}");
    let shared = node_state(c);
    if let Some(key) = shared.borrow().apis.builtin_cache.get(&cache).copied() {
        return Ok(key);
    }
    let key = c.private_symbol_rooted(Some(name));
    let retained = c.retain(key)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(cache, retained);
    Ok(key)
}

fn put_slot_named(
    c: &mut Context<'_>,
    object: RootId,
    name: &'static str,
    value: RootId,
) -> Result<(), RootedError> {
    let key = private_key(c, name)?;
    c.set_property_rooted(object, key, value, object).map(drop)
}

fn put_bool_named(
    c: &mut Context<'_>,
    object: RootId,
    name: &'static str,
    value: bool,
) -> Result<(), RootedError> {
    let value = c.boolean(value);
    put_slot_named(c, object, name, value)
}

fn get_named(c: &mut Context<'_>, object: RootId, name: &'static str) -> Outcome {
    let key = private_key(c, name)?;
    c.get_property_rooted(object, key)
}

/// Queue or write one command's text, as `autoCommit` asks; returns `this`.
fn readline_command(c: &mut Context<'_>, this: RootId, data: &str) -> Outcome {
    let stream = get_named(c, this, "#stream")?;
    let auto = get_named(c, this, "#autoCommit")?;
    let data = text(c, data);
    if c.truthy_rooted(auto)? {
        call_method(c, stream, "write", &[data])?;
    } else {
        let todo = get_named(c, this, "#todo")?;
        call_method(c, todo, "push", &[data])?;
    }
    Ok(this)
}

fn integer_argument(c: &mut Context<'_>, value: RootId, name: &str) -> Result<f64, RootedError> {
    let minimum = f64::from(i32::MIN);
    let maximum = c.number(f64::from(i32::MAX));
    crate::modules::util_shared_vm::validate_integer(c, value, name, minimum, maximum)
}

/// `readline.clearLine(dir)`.
pub(crate) fn readline_clear_line(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let direction = arg(c, args, 0);
    let direction = integer_argument(c, direction, "dir")?;
    let data = if direction < 0.0 {
        CLEAR_TO_LINE_BEGINNING
    } else if direction > 0.0 {
        CLEAR_TO_LINE_END
    } else {
        CLEAR_LINE
    };
    readline_command(c, this, data)
}

pub(crate) fn readline_clear_screen_down(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Outcome {
    readline_command(c, this, CLEAR_SCREEN_DOWN)
}

/// `readline.cursorTo(x[, y])`.
pub(crate) fn readline_cursor_to(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (x, y) = (arg(c, args, 0), arg(c, args, 1));
    let column = integer_argument(c, x, "x")?;
    let column = parameter(c, column + 1.0)?;
    let data = if is_undefined(c, y) {
        format!("\x1b[{column}G")
    } else {
        let row = integer_argument(c, y, "y")?;
        format!("\x1b[{};{column}H", parameter(c, row + 1.0)?)
    };
    readline_command(c, this, &data)
}

/// `readline.moveCursor(dx, dy)`.
pub(crate) fn readline_move_cursor(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (dx, dy) = (arg(c, args, 0), arg(c, args, 1));
    let dx = integer_argument(c, dx, "dx")?;
    let dy = integer_argument(c, dy, "dy")?;
    if dx == 0.0 && dy == 0.0 {
        return Ok(this);
    }
    let data = movement_text(c, dx, dy)?;
    readline_command(c, this, &data)
}

/// `readline.commit()`: write the queued commands; a promise of the write.
pub(crate) fn readline_commit(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let stream = get_named(c, this, "#stream")?;
    let todo = get_named(c, this, "#todo")?;
    let commands = c.array_like_values_rooted(todo)?;
    let mut joined = Vec::new();
    for command in commands {
        joined.extend(units_of(c, command)?);
    }
    let empty = c.array_rooted(&[])?;
    put_slot_named(c, this, "#todo", empty)?;
    let promise = c.pending_promise_rooted()?;
    let data = c.string_units_rooted(&joined);
    let resolve = closure(
        c,
        crate::host::shared_vm::operation!("readlineQuestionResolve"),
        "",
        &[promise],
    )?;
    call_method(c, stream, "write", &[data, resolve])?;
    Ok(promise)
}

/// `readline.rollback()`: drop the queued commands.
pub(crate) fn readline_rollback(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let empty = c.array_rooted(&[])?;
    put_slot_named(c, this, "#todo", empty)?;
    Ok(this)
}
