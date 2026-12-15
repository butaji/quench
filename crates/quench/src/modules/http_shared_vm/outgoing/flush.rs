//! Moving buffered output: the flush members, the `_flushOutput` that writes the buffer to a
//! socket, `_flush` once the socket is assigned, and `pipe`'s refusal.

use super::callbacks::callback_member;
use super::write::{on_pending_data, send};
use super::*;
use crate::modules::stream_shared_vm::errors::{self, StreamError};

/// `_finish`, `_flush`, `_flushOutput`, `flushHeaders` and `pipe`: moving the buffered output.
pub(super) fn flush_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    match member {
        Member::Finish => {
            emit(c, this, "prefinish", &[])?;
            Ok(c.undefined())
        }
        Member::Flush => {
            flush(c, this)?;
            Ok(c.undefined())
        }
        Member::FlushOutput => {
            let socket = arg(c, args, 0);
            flush_output(c, this, socket)
        }
        Member::FlushHeaders => {
            flush_headers(c, this)?;
            Ok(c.undefined())
        }
        Member::Pipe => pipe(c, this),
        Member::Construct
        | Member::Errored
        | Member::Closed
        | Member::WritableFinished
        | Member::WritableObjectMode
        | Member::WritableLength
        | Member::WritableHighWaterMark
        | Member::WritableCorked
        | Member::Connection
        | Member::SetConnection
        | Member::RenderHeaders
        | Member::Cork
        | Member::Uncork
        | Member::SetTimeout
        | Member::Destroy
        | Member::Send
        | Member::WriteRaw
        | Member::StoreHeader
        | Member::SetHeader
        | Member::SetHeaders
        | Member::AppendHeader
        | Member::GetHeader
        | Member::GetHeaderNames
        | Member::GetRawHeaderNames
        | Member::GetHeaders
        | Member::HasHeader
        | Member::RemoveHeader
        | Member::ImplicitHeader
        | Member::HeadersSent
        | Member::WritableEnded
        | Member::WritableNeedDrain
        | Member::Write
        | Member::AddTrailers
        | Member::End
        | Member::OnFinish
        | Member::EmitError
        | Member::UncorkSocket
        | Member::SocketSetTimeout
        | Member::SocketDestroy => callback_member(c, args, member),
    }
}

/// `pipe()` is not supported: the message emits `CannotPipe`.
fn pipe(c: &mut Context<'_>, this: RootId) -> Outcome {
    let error = errors::create(c, StreamError::CannotPipe)?;
    emit(c, this, "error", &[error])?;
    Ok(c.undefined())
}

pub(crate) fn flush_output(c: &mut Context<'_>, this: RootId, socket: RootId) -> Outcome {
    while corked(c, this)? > 0.0 {
        let corked = corked(c, this)?;
        let value = c.number(corked - 1.0);
        put_slot(c, this, Slot::Corked, value)?;
        call_method(c, socket, "cork", &[])?;
    }
    let output = get(c, this, "outputData")?;
    let entries = c.array_like_values_rooted(output)?;
    if entries.is_empty() {
        return Ok(c.undefined());
    }
    call_method(c, socket, "cork", &[])?;
    let mut written = c.undefined();
    for entry in entries {
        let data = get(c, entry, "data")?;
        let encoding = get(c, entry, "encoding")?;
        let callback = get(c, entry, "callback")?;
        let null = c.null();
        put(c, entry, "data", null)?;
        written = call_method(c, socket, "write", &[data, encoding, callback])?;
    }
    call_method(c, socket, "uncork", &[])?;
    let output = c.array_rooted(&[])?;
    put(c, this, "outputData", output)?;
    let size = number(c, this, "outputSize")?;
    on_pending_data(c, this, -size)?;
    put_number(c, this, "outputSize", 0.0)?;
    Ok(written)
}

/// `_flush()`: the output buffered before the socket came, then `_finish` or `drain`.
pub(crate) fn flush(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let socket = socket(c, this)?;
    if is_nullish(c, socket) || !truthy_member(c, socket, "writable")? {
        return Ok(());
    }
    let written = flush_output(c, this, socket)?;
    if truthy_member(c, this, "finished")? {
        call_method(c, this, "_finish", &[])?;
    } else if c.truthy_rooted(written)? {
        let need = get_slot(c, this, Slot::NeedDrain)?;
        if c.truthy_rooted(need)? {
            let no = c.boolean(false);
            put_slot(c, this, Slot::NeedDrain, no)?;
            emit(c, this, "drain", &[])?;
        }
    }
    Ok(())
}

fn flush_headers(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    if !truthy_member(c, this, "_header")? {
        call_method(c, this, "_implicitHeader", &[])?;
    }
    let empty = c.string_rooted("");
    let undefined = c.undefined();
    send(c, this, empty, undefined, undefined).map(drop)
}
