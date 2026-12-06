//! `OutgoingMessage.call(this, options)`: the fields Node's constructor assigns, in order.

use super::*;

/// `OutgoingMessage.call(this, options)`: the fields Node's constructor assigns, in order.
pub(crate) fn initialize(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let stream_module = crate::modules::stream_shared_vm::module(c)?;
    let stream = get(c, stream_module, "Stream")?;
    c.call_rooted(stream, this, &[])?;
    let output = c.array_rooted(&[])?;
    put(c, this, "outputData", output)?;
    put_number(c, this, "outputSize", 0.0)?;
    initialize_flags(c, this)?;
    initialize_slots(c, this)?;
    initialize_options(c, this, options)
}

/// The boolean fields the constructor sets: the writable state and the keep-alive,
/// chunking and removed-header flags.
fn initialize_flags(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    put_bool(c, this, "writable", true)?;
    put_bool(c, this, "destroyed", false)?;
    put_bool(c, this, "_last", false)?;
    put_bool(c, this, "chunkedEncoding", false)?;
    put_bool(c, this, "shouldKeepAlive", true)?;
    put_bool(c, this, "maxRequestsOnConnectionReached", false)?;
    put_bool(c, this, "_defaultKeepAlive", true)?;
    put_bool(c, this, "useChunkedEncodingByDefault", true)?;
    put_bool(c, this, "sendDate", false)?;
    put_bool(c, this, "_removedConnection", false)?;
    put_bool(c, this, "_removedContLen", false)?;
    put_bool(c, this, "_removedTE", false)?;
    put_bool(c, this, "strictContentLength", false)
}

/// The slots and remaining fields the constructor sets, with their initial values.
fn initialize_slots(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let zero = c.number(0.0);
    put_slot(c, this, Slot::BytesWritten, zero)?;
    let null = c.null();
    put(c, this, "_contentLength", null)?;
    put_bool(c, this, "_hasBody", true)?;
    let empty = c.string_rooted("");
    put(c, this, "_trailer", empty)?;
    let no = c.boolean(false);
    put_slot(c, this, Slot::NeedDrain, no)?;
    put_bool(c, this, "finished", false)?;
    put_bool(c, this, "_headerSent", false)?;
    put_slot(c, this, Slot::Corked, zero)?;
    put_bool(c, this, "_closed", false)?;
    put_slot(c, this, Slot::Socket, null)?;
    put(c, this, "_header", null)?;
    put_slot(c, this, Slot::OutHeaders, null)?;
    put_number(c, this, "_keepAliveTimeout", 0.0)?;
    let nop = crate::modules::stream_shared_vm::intrinsic(c, |i| i.nop)?;
    put(c, this, "_onPendingData", nop)?;
    put_slot(c, this, Slot::Errored, null)
}

/// The `highWaterMark` and `rejectNonStandardBodyWrites` options, each defaulting when the
/// options object or the option is absent.
fn initialize_options(
    c: &mut Context<'_>,
    this: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let options_given = !is_nullish(c, options);
    let mark = if options_given {
        get(c, options, "highWaterMark")?
    } else {
        c.undefined()
    };
    let mark = if is_nullish(c, mark) {
        c.number(DEFAULT_HIGH_WATER_MARK)
    } else {
        mark
    };
    put_slot(c, this, Slot::HighWaterMark, mark)?;
    let reject = if options_given {
        get(c, options, "rejectNonStandardBodyWrites")?
    } else {
        c.undefined()
    };
    let reject = if is_nullish(c, reject) {
        c.boolean(false)
    } else {
        reject
    };
    put_slot(c, this, Slot::RejectNonStandardBodyWrites, reject)
}
