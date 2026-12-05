//! `fs.ReadStream` and `fs.WriteStream` (internal/fs/streams.js): a `Readable` and a
//! `Writable` over a file the stream opens, or a descriptor it is given.
//!
//! A stream does its I/O through `options.fs` when one is given, as Node's does through
//! `this[kFs]`; otherwise through the host's descriptor table, completing each operation
//! from the immediate queue as a threadpool completion arrives after the current turn.

#[path = "streams/classes.rs"]
mod classes;
#[path = "streams/construct.rs"]
mod construct;
#[path = "streams/operations.rs"]
mod operations;
#[path = "streams/options.rs"]
mod options;
#[path = "streams/reading.rs"]
mod reading;
#[path = "streams/writing.rs"]
mod writing;

pub(crate) use classes::{
    read_auto_close, read_stream_class, set_read_auto_close, set_write_auto_close,
    write_auto_close, write_stream_class,
};
pub(crate) use construct::{
    custom_failed, custom_opened, deprecated_open, opened, read_construct, write_construct,
};
pub(crate) use operations::{closed, complete, complete_operation, destroy, flushed, io_done};
pub(crate) use reading::{pending, read, read_chunk, read_close, read_stream};
pub(crate) use writing::{write, write_close, write_done, write_stream, writev, written};

use crate::modules::js::{Context, Outcome, put_slot};
/// The largest integer a position may be, `Number.MAX_SAFE_INTEGER`.
use quench_runtime::units::MAX_SAFE_INTEGER;
use quench_runtime::{RootId, RootedError, ValueType};

/// The private symbols a stream keys its state with.
#[derive(Clone, Copy)]
enum Slot {
    /// `kFs`: the operations the stream uses, or `null` for the host's own.
    Fs,
    /// `kIsPerformingIO`.
    IsPerformingIo,
    /// `kIoDone`: the event an operation finishing on a destroyed stream emits.
    IoDone,
}

impl Slot {
    fn description(self) -> &'static str {
        match self {
            Self::Fs => "kFs",
            Self::IsPerformingIo => "kIsPerformingIO",
            Self::IoDone => "kIoDone",
        }
    }
}

fn slot(c: &mut Context<'_>, which: Slot) -> Outcome {
    let key = format!("\0fs:{}", which.description());
    let shared = crate::modules::js::node_state(c);
    if let Some(symbol) = shared.borrow().builtin_cache.get(&key).copied() {
        return Ok(symbol);
    }
    let symbol = c.symbol_rooted(Some(which.description()));
    let retained = c.retain(symbol)?;
    shared.borrow_mut().builtin_cache.insert(key, retained);
    Ok(symbol)
}

impl crate::modules::js::SlotKey for Slot {
    #[inline]
    fn key(self, c: &mut Context<'_>) -> Outcome {
        slot(c, self)
    }
}

fn performing_io(c: &mut Context<'_>, stream: RootId, value: bool) -> Result<(), RootedError> {
    let value = c.boolean(value);
    put_slot(c, stream, Slot::IsPerformingIo, value)
}

fn is_function(c: &Context<'_>, value: RootId) -> bool {
    matches!(c.value_type_rooted(value), Some(ValueType::Function))
}

fn is_number(c: &Context<'_>, value: RootId) -> bool {
    matches!(c.value_type_rooted(value), Some(ValueType::Number))
}

fn thrown(c: &mut Context<'_>, built: Outcome) -> RootedError {
    match built {
        Ok(error) => c.throw(error),
        Err(error) => error,
    }
}

fn invalid_type(c: &mut Context<'_>, value: RootId, name: &str, expected: &str) -> RootedError {
    match crate::modules::util_shared_vm::argument_type_error_with_expected(
        c, value, name, expected,
    ) {
        Ok(error) | Err(error) => error,
    }
}

fn require_function(c: &mut Context<'_>, value: RootId, name: &str) -> Result<(), RootedError> {
    if is_function(c, value) {
        Ok(())
    } else {
        Err(invalid_type(c, value, name, "of type function"))
    }
}

/// `validateInteger(value, name, 0)`.
fn non_negative_integer(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<f64, RootedError> {
    let maximum = c.number(MAX_SAFE_INTEGER);
    crate::modules::util_shared_vm::validate_integer(c, value, name, 0.0, maximum)
}
