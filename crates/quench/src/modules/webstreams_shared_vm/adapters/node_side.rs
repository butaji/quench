//! The Node stream's callbacks (`read`, `write`, `writev`, `final`, `destroy`) and the
//! reader/writer settlements they react to.
use super::steps::{
    convert_chunk, invoke_callback, node_destroy, react, reader_read, writer_close, writer_ready,
    writer_write,
};
use super::*;
use crate::modules::js::WRITE_CALLBACK_ARG;

/// `read(size)` and the results of the reader's `read()`.
pub(super) fn read_member(c: &mut Context<'_>, member: NodeRead, args: &[RootId]) -> Outcome {
    match member {
        NodeRead::NodeRead => {
            let [state] = captured(c)?;
            let read = reader_read(c, state)?;
            react(
                c,
                read,
                Member::NodeReadResult,
                Member::NodeReadFailed,
                &[state],
            )?;
            Ok(c.undefined())
        }
        NodeRead::NodeReadResult => {
            let [state] = captured(c)?;
            let result = arg(c, args, 0);
            let node = get(c, state, NODE)?;
            let done = get(c, result, "done")?;
            let value = if c.truthy_rooted(done)? {
                c.null()
            } else {
                get(c, result, "value")?
            };
            call(c, node, "push", &[value])?;
            Ok(c.undefined())
        }
        NodeRead::NodeReadFailed => {
            let [state] = captured(c)?;
            let error = arg(c, args, 0);
            let node = get(c, state, NODE)?;
            destroyer(c, node, error)?;
            Ok(c.undefined())
        }
    }
}

/// The reader or writer closing or failing: the Node stream's flags and its teardown.
pub(super) fn settle_member(c: &mut Context<'_>, member: Settle, args: &[RootId]) -> Outcome {
    match member {
        Settle::NodeReaderClosed => {
            let [state] = captured(c)?;
            put_flag(c, state, READABLE_CLOSED, true)?;
            Ok(c.undefined())
        }
        Settle::NodeReaderFailed | Settle::NodeWriterFailed => {
            let [state] = captured(c)?;
            put_flag(c, state, READABLE_CLOSED, true)?;
            put_flag(c, state, WRITABLE_CLOSED, true)?;
            let error = arg(c, args, 0);
            let node = get(c, state, NODE)?;
            destroyer(c, node, error)?;
            Ok(c.undefined())
        }
        Settle::Ignore => Ok(c.undefined()),
        Settle::NodeWriterClosed => {
            let [state] = captured(c)?;
            put_flag(c, state, WRITABLE_CLOSED, true)?;
            let node = get(c, state, NODE)?;
            if !truthy_tri(utils::is_writable_ended(c, node)?) {
                let error = crate::modules::stream_shared_vm::errors::create(
                    c,
                    crate::modules::stream_shared_vm::errors::StreamError::PrematureClose,
                )?;
                destroyer(c, node, error)?;
            }
            Ok(c.undefined())
        }
    }
}

/// `write(chunk, encoding, callback)` and the writer's readiness and completion.
pub(super) fn write_member(c: &mut Context<'_>, member: NodeWrite, args: &[RootId]) -> Outcome {
    match member {
        NodeWrite::NodeWrite => {
            let [state] = captured(c)?;
            write_chunk(c, state, args)
        }
        NodeWrite::NodeWriteReady => {
            let [state, captures] = captured(c)?;
            let chunk = get(c, captures, "chunk")?;
            let written = writer_write(c, state, chunk)?;
            react(
                c,
                written,
                Member::NodeWriteDone,
                Member::NodeWriteDone,
                &[state, captures],
            )
        }
        NodeWrite::NodeWriteDone => {
            let [state, captures] = captured(c)?;
            let callback = get(c, captures, CALLBACK)?;
            let error = arg(c, args, 0);
            let undefined = c.undefined();
            if let Err(thrown) =
                super::super::attempt(c.call_rooted(callback, undefined, &[error]))?
            {
                let node = get(c, state, NODE)?;
                destroyer(c, node, thrown)?;
            }
            Ok(c.undefined())
        }
    }
}

/// `write(chunk, encoding, callback)`: the chunk is converted, then written once the writer
/// is ready.
fn write_chunk(c: &mut Context<'_>, state: RootId, args: &[RootId]) -> Outcome {
    let (chunk, encoding, callback) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, WRITE_CALLBACK_ARG),
    );
    let chunk = convert_chunk(c, state, chunk, encoding)?;
    let captures = record(c, &["chunk", CALLBACK], &[chunk, callback])?;
    let ready = writer_ready(c, state)?;
    react(
        c,
        ready,
        Member::NodeWriteReady,
        Member::NodeWriteDone,
        &[state, captures],
    )?;
    Ok(c.undefined())
}

/// `writev(chunks, callback)`: every buffered chunk is written once the writer is ready.
pub(super) fn writev_member(c: &mut Context<'_>, member: Writev, args: &[RootId]) -> Outcome {
    match member {
        Writev::NodeWritev => {
            let [state] = captured(c)?;
            writev_chunks(c, state, args)
        }
        Writev::NodeWritevReady => {
            let [state, captures] = captured(c)?;
            write_entries(c, state, captures)
        }
        Writev::NodeWritevDone => {
            let [state, captures] = captured(c)?;
            let callback = get(c, captures, CALLBACK)?;
            let error = arg(c, args, 0);
            let error = if c.is_array_rooted(error)? || is_undefined(c, error) {
                c.undefined()
            } else {
                error
            };
            invoke_callback(c, state, callback, error, false)?;
            Ok(c.undefined())
        }
        Writev::NodeFinal => {
            let [state] = captured(c)?;
            let callback = arg(c, args, 0);
            node_final(c, state, callback)
        }
    }
}

/// The `chunks` of a `writev`, captured with the callback, once the writer is ready.
fn writev_chunks(c: &mut Context<'_>, state: RootId, args: &[RootId]) -> Outcome {
    let (chunks, callback) = (arg(c, args, 0), arg(c, args, 1));
    let captures = record(c, &["chunks", CALLBACK], &[chunks, callback])?;
    let ready = writer_ready(c, state)?;
    react(
        c,
        ready,
        Member::NodeWritevReady,
        Member::NodeWritevDone,
        &[state, captures],
    )?;
    Ok(c.undefined())
}

/// Writes each captured `{ chunk }` entry, then settles their combined promise.
fn write_entries(c: &mut Context<'_>, state: RootId, captures: RootId) -> Outcome {
    let chunks = get(c, captures, "chunks")?;
    let mut writes = Vec::new();
    for entry in c.array_like_values_rooted(chunks)? {
        let chunk = get(c, entry, "chunk")?;
        writes.push(writer_write(c, state, chunk)?);
    }
    let all = super::super::pipe::all(c, &writes)?;
    react(
        c,
        all,
        Member::NodeWritevDone,
        Member::NodeWritevDone,
        &[state, captures],
    )
}

/// `final(callback)`: closes the writer unless it is closed, then calls back when it settles.
fn node_final(c: &mut Context<'_>, state: RootId, callback: RootId) -> Outcome {
    if !flag(c, state, WRITABLE_CLOSED)? {
        let closed = writer_close(c, state)?;
        let captures = record(c, &[CALLBACK], &[callback])?;
        let fulfilled = function(c, Member::NodeWritevDone, "", &[state, captures])?;
        then(c, closed, fulfilled, fulfilled)?;
    }
    Ok(c.undefined())
}

/// `destroy(error, callback)` and its completions; the later ticks that destroy or throw.
pub(super) fn destroy_member(c: &mut Context<'_>, member: Destroy, args: &[RootId]) -> Outcome {
    match member {
        Destroy::NodeDestroy => {
            let [state] = captured(c)?;
            let (error, callback) = (arg(c, args, 0), arg(c, args, 1));
            node_destroy(c, state, error, callback)?;
            Ok(c.undefined())
        }
        Destroy::NodeDestroyDone => {
            let [state, captures] = captured(c)?;
            let remaining = super::super::num(c, captures, "remaining")? - 1.0;
            super::super::put_num(c, captures, "remaining", remaining)?;
            if remaining <= 0.0 {
                let callback = get(c, captures, CALLBACK)?;
                let error = get(c, captures, ERROR)?;
                invoke_callback(c, state, callback, error, true)?;
            }
            Ok(c.undefined())
        }
        Destroy::NodeDestroyLater => {
            let [state, error] = captured(c)?;
            let node = get(c, state, NODE)?;
            destroyer(c, node, error)?;
            Ok(c.undefined())
        }
        Destroy::NodeThrowLater => {
            let [_, error] = captured(c)?;
            Err(c.throw(error))
        }
    }
}
