//! The `readline` and `readline/promises` modules: line interfaces over a readable input,
//! the terminal cursor commands, and the keypress decoder `emitKeypressEvents` installs.
//!
//! An interface keeps its state where Node keeps it, as properties of the instance (`line`,
//! `cursor`, `history`, ...) and its private fields under the symbols Node names them with;
//! the legacy `readline.Interface` exposes those as `_`-prefixed members.

mod async_iterator;
mod code_units;
mod construction;
mod cursor;
mod entry;
mod history;
mod input_listeners;
mod install;
mod interface_methods;
mod key_codes;
mod keypress;
mod legacy;
mod line_edit;
mod question;
mod readline_class;
mod slot;
mod tty_write;
use slot::Slot;

pub(crate) use crate::modules::keys::DEFAULT_PROMPT;
pub(crate) use async_iterator::{
    async_iterator, iterator_close, iterator_error, iterator_line, iterator_next, iterator_return,
    iterator_self, iterator_throw,
};
pub(crate) use code_units::character_width;
pub(crate) use construction::{
    completer_adapter, interface_constructor, legacy_constructor, promises_constructor,
};
pub(crate) use cursor::{clear_line, clear_screen_down, cursor_to, move_cursor};
pub(crate) use entry::{module, promises_module};
pub(crate) use history::{add_history, history_next, history_prev};
pub(crate) use input_listeners::{
    aborted, detach, input_data, input_end, input_error, input_keypress, input_term_end,
    output_resize, unlisten_abort,
};
pub(crate) use interface_methods::{
    close, columns, dispose, get_cursor_pos, get_display_pos, get_prompt, on_line, pause, prompt,
    question_cancel, question_internal, refresh_line, resume, set_prompt, set_raw_mode, write,
    write_to_output,
};
pub(crate) use keypress::{emit_keypress_events, keypress_data, keypress_new_listener};
pub(crate) use legacy::{alias_get, create_interface, field_get, field_set};
pub(crate) use line_edit::{
    clear_current_line, delete_left, delete_line_left, delete_line_right, delete_right,
    insert_string, line, move_cursor_by, normal_write,
};
pub(crate) use question::{
    question, question_abort, question_abort_reject, question_answered, question_promise,
    question_reject, question_resolve,
};
pub(crate) use readline_class::{
    readline_clear_line, readline_clear_screen_down, readline_commit, readline_constructor,
    readline_cursor_to, readline_move_cursor, readline_rollback,
};
pub(crate) use tty_write::tty_write;

use crate::modules::js::{Context, Outcome, arg, get, get_slot, node_state, put};
use crate::modules::node_errors_shared_vm::{Plain, plain_coded};
use quench_runtime::{RootId, RootedError, ValueType};

const MODULE_CACHE: &str = "\0builtin:readline";
const PROMISES_CACHE: &str = "\0builtin:readline/promises";

/// `kHistorySize`: the history kept by default.
const HISTORY_SIZE: f64 = 30.0;
/// `kMincrlfDelay`: the shortest delay a `\r\n` pair may span.
const MIN_CRLF_DELAY: f64 = 100.0;
/// `ESCAPE_CODE_TIMEOUT`, in milliseconds.
const ESCAPE_CODE_TIMEOUT: f64 = 500.0;
/// The columns a tab stop spans by default.
const TAB_SIZE: f64 = 8.0;

/// The lines the async iterator buffers before pausing the input.
const ITERATOR_HIGH_WATER_MARK: f64 = 1024.0;
/// `historyIndex` when no history entry is shown.
const NO_HISTORY_ENTRY: f64 = -1.0;

const TAB: u16 = b'\t' as u16;
/// The first code point outside the Basic Multilingual Plane: two UTF-16 units.
const SUPPLEMENTARY_PLANE: u32 = 0x10000;

/// The CSI sequences the cursor commands write.
const CLEAR_TO_LINE_BEGINNING: &str = "\x1b[1K";
const CLEAR_TO_LINE_END: &str = "\x1b[0K";
const CLEAR_LINE: &str = "\x1b[2K";
const CLEAR_SCREEN_DOWN: &str = "\x1b[0J";

fn slot(c: &mut Context<'_>, which: Slot) -> Outcome {
    let shared = node_state(c);
    let found = shared
        .borrow()
        .builtin_cache
        .get(&which.cache_key())
        .copied();
    if let Some(symbol) = found {
        return Ok(symbol);
    }
    let symbol = c.symbol_rooted(Some(which.description()));
    let retained = c.retain(symbol)?;
    shared
        .borrow_mut()
        .builtin_cache
        .insert(which.cache_key(), retained);
    Ok(symbol)
}

impl crate::modules::js::SlotKey for Slot {
    #[inline]
    fn key(self, c: &mut Context<'_>) -> Outcome {
        slot(c, self)
    }
}

/// `this[slot](...args)`, through whatever the slot resolves to.
fn call_slot(c: &mut Context<'_>, object: RootId, which: Slot, args: &[RootId]) -> Outcome {
    let method = get_slot(c, object, which)?;
    c.call_rooted(method, object, args)
}

fn text(c: &mut Context<'_>, value: &str) -> RootId {
    c.string_rooted(value)
}

/// The first `N` arguments of a call; a missing one reads as `undefined`.
fn arguments<const N: usize>(c: &mut Context<'_>, args: &[RootId]) -> [RootId; N] {
    std::array::from_fn(|index| arg(c, args, index))
}

fn units_of(c: &mut Context<'_>, value: RootId) -> Result<Vec<u16>, RootedError> {
    match c.string_code_units(value)? {
        Some(units) => Ok(units),
        None => c.to_string_code_units(value),
    }
}

fn member_units(c: &mut Context<'_>, object: RootId, name: &str) -> Result<Vec<u16>, RootedError> {
    let value = get(c, object, name)?;
    units_of(c, value)
}

fn put_units(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
    units: &[u16],
) -> Result<(), RootedError> {
    let value = c.string_units_rooted(units);
    put(c, object, name, value)
}

fn now() -> f64 {
    quench_runtime::clock::note_input("the clock");
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_millis() as f64)
}

fn is_function(c: &Context<'_>, value: RootId) -> bool {
    matches!(c.value_type_rooted(value), Some(ValueType::Function))
}

fn is_number(c: &Context<'_>, value: RootId) -> bool {
    matches!(c.value_type_rooted(value), Some(ValueType::Number))
}

fn number_of(c: &Context<'_>, value: RootId) -> Option<f64> {
    c.rooted_value(value).and_then(|value| value.as_number())
}

fn thrown(c: &mut Context<'_>, built: Outcome) -> RootedError {
    match built {
        Ok(error) => c.throw(error),
        Err(error) => error,
    }
}

fn invalid_type(c: &mut Context<'_>, value: RootId, name: &str, expected: &str) -> RootedError {
    match super::util_shared_vm::argument_type_error_with_expected(c, value, name, expected) {
        Ok(error) | Err(error) => error,
    }
}

fn invalid_value(c: &mut Context<'_>, value: RootId, name: &str) -> RootedError {
    match super::util_shared_vm::argument_value_error(c, value, name, "is invalid") {
        Ok(error) | Err(error) => error,
    }
}

fn require_function(c: &mut Context<'_>, value: RootId, name: &str) -> Result<(), RootedError> {
    if c.is_callable_rooted(value)? {
        Ok(())
    } else {
        Err(invalid_type(c, value, name, "of type function"))
    }
}

/// `new AbortError(message)`.
fn abort_error(c: &mut Context<'_>, message: &str) -> Outcome {
    let error = plain_coded(c, Plain::Error, "ABORT_ERR", message)?;
    let name = text(c, "AbortError");
    put(c, error, "name", name)?;
    Ok(error)
}

/// `ERR_USE_AFTER_CLOSE('readline')`.
fn use_after_close(c: &mut Context<'_>) -> RootedError {
    let built = c.error_rooted("readline was closed").and_then(|error| {
        super::node_errors_shared_vm::decorate_error(
            c,
            error,
            crate::modules::codes::USE_AFTER_CLOSE,
        )?;
        Ok(error)
    });
    thrown(c, built)
}
