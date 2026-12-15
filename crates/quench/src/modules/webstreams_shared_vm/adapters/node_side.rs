//! The Node stream's callbacks (`read`, `write`, `writev`, `final`, `destroy`) and the
//! reader/writer settlements they react to. Pipeline members fall through to `pipeline`.
use super::steps::{
    convert_chunk, invoke_callback, node_destroy, react, reader_read, writer_close, writer_ready,
    writer_write,
};
use super::*;
use crate::modules::js::WRITE_CALLBACK_ARG;

/// Routes the Node-side members; anything else is a pipeline member.
pub(super) fn member(c: &mut Context<'_>, member: Member, args: &[RootId]) -> Outcome {
    match member {
        Member::NodeRead | Member::NodeReadResult | Member::NodeReadFailed => {
            read_member(c, member, args)
        }
        Member::NodeReaderClosed
        | Member::NodeReaderFailed
        | Member::NodeWriterFailed
        | Member::NodeWriterClosed
        | Member::Ignore => settle_member(c, member, args),
        Member::NodeWrite | Member::NodeWriteReady | Member::NodeWriteDone => {
            write_member(c, member, args)
        }
        Member::NodeWritev
        | Member::NodeWritevReady
        | Member::NodeWritevDone
        | Member::NodeFinal => writev_member(c, member, args),
        Member::NodeDestroy
        | Member::NodeDestroyDone
        | Member::NodeDestroyLater
        | Member::NodeThrowLater => destroy_member(c, member, args),
        Member::ReadableToWeb
        | Member::ReadableFromWeb
        | Member::WritableToWeb
        | Member::WritableFromWeb
        | Member::DuplexToWeb
        | Member::DuplexFromWeb
        | Member::SourceStart
        | Member::SourcePull
        | Member::SourceCancel
        | Member::SourceData
        | Member::SourceFinished
        | Member::SinkStart
        | Member::SinkWrite
        | Member::SinkAbort
        | Member::SinkClose
        | Member::SinkDrain
        | Member::SinkFinished
        | Member::SinkBackpressureFulfilled
        | Member::SinkBackpressureRejected
        | Member::PumpResult
        | Member::PumpSyncValue
        | Member::PumpReady
        | Member::PumpDrained
        | Member::PumpClosed
        | Member::PumpFailed
        | Member::PumpAborted
        | Member::PumpAbortFailed => super::pipeline::member(c, member, args),
    }
}

/// `read(size)` and the results of the reader's `read()`.
fn read_member(c: &mut Context<'_>, member: Member, args: &[RootId]) -> Outcome {
    match member {
        Member::NodeRead => {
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
        Member::NodeReadResult => {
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
        Member::ReadableToWeb
        | Member::ReadableFromWeb
        | Member::WritableToWeb
        | Member::WritableFromWeb
        | Member::DuplexToWeb
        | Member::DuplexFromWeb
        | Member::SourceStart
        | Member::SourcePull
        | Member::SourceCancel
        | Member::SourceData
        | Member::SourceFinished
        | Member::SinkStart
        | Member::SinkWrite
        | Member::SinkAbort
        | Member::SinkClose
        | Member::SinkDrain
        | Member::SinkFinished
        | Member::SinkBackpressureFulfilled
        | Member::SinkBackpressureRejected
        | Member::NodeReadFailed
        | Member::NodeReaderClosed
        | Member::NodeReaderFailed
        | Member::NodeWrite
        | Member::NodeWritev
        | Member::NodeFinal
        | Member::NodeWriteReady
        | Member::NodeWritevReady
        | Member::NodeWriteDone
        | Member::NodeWritevDone
        | Member::NodeWriterClosed
        | Member::NodeWriterFailed
        | Member::NodeDestroy
        | Member::NodeDestroyDone
        | Member::NodeDestroyLater
        | Member::NodeThrowLater
        | Member::Ignore
        | Member::PumpResult
        | Member::PumpSyncValue
        | Member::PumpReady
        | Member::PumpDrained
        | Member::PumpClosed
        | Member::PumpFailed
        | Member::PumpAborted
        | Member::PumpAbortFailed => {
            let [state] = captured(c)?;
            let error = arg(c, args, 0);
            let node = get(c, state, NODE)?;
            destroyer(c, node, error)?;
            Ok(c.undefined())
        }
    }
}

/// The reader or writer closing or failing: the Node stream's flags and its teardown.
fn settle_member(c: &mut Context<'_>, member: Member, args: &[RootId]) -> Outcome {
    match member {
        Member::NodeReaderClosed => {
            let [state] = captured(c)?;
            put_flag(c, state, READABLE_CLOSED, true)?;
            Ok(c.undefined())
        }
        Member::NodeReaderFailed | Member::NodeWriterFailed => {
            let [state] = captured(c)?;
            put_flag(c, state, READABLE_CLOSED, true)?;
            put_flag(c, state, WRITABLE_CLOSED, true)?;
            let error = arg(c, args, 0);
            let node = get(c, state, NODE)?;
            destroyer(c, node, error)?;
            Ok(c.undefined())
        }
        Member::Ignore => Ok(c.undefined()),
        Member::ReadableToWeb
        | Member::ReadableFromWeb
        | Member::WritableToWeb
        | Member::WritableFromWeb
        | Member::DuplexToWeb
        | Member::DuplexFromWeb
        | Member::SourceStart
        | Member::SourcePull
        | Member::SourceCancel
        | Member::SourceData
        | Member::SourceFinished
        | Member::SinkStart
        | Member::SinkWrite
        | Member::SinkAbort
        | Member::SinkClose
        | Member::SinkDrain
        | Member::SinkFinished
        | Member::SinkBackpressureFulfilled
        | Member::SinkBackpressureRejected
        | Member::NodeRead
        | Member::NodeReadResult
        | Member::NodeReadFailed
        | Member::NodeWrite
        | Member::NodeWritev
        | Member::NodeFinal
        | Member::NodeWriteReady
        | Member::NodeWritevReady
        | Member::NodeWriteDone
        | Member::NodeWritevDone
        | Member::NodeWriterClosed
        | Member::NodeDestroy
        | Member::NodeDestroyDone
        | Member::NodeDestroyLater
        | Member::NodeThrowLater
        | Member::PumpResult
        | Member::PumpSyncValue
        | Member::PumpReady
        | Member::PumpDrained
        | Member::PumpClosed
        | Member::PumpFailed
        | Member::PumpAborted
        | Member::PumpAbortFailed => {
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
fn write_member(c: &mut Context<'_>, member: Member, args: &[RootId]) -> Outcome {
    match member {
        Member::NodeWrite => {
            let [state] = captured(c)?;
            write_chunk(c, state, args)
        }
        Member::NodeWriteReady => {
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
        Member::ReadableToWeb
        | Member::ReadableFromWeb
        | Member::WritableToWeb
        | Member::WritableFromWeb
        | Member::DuplexToWeb
        | Member::DuplexFromWeb
        | Member::SourceStart
        | Member::SourcePull
        | Member::SourceCancel
        | Member::SourceData
        | Member::SourceFinished
        | Member::SinkStart
        | Member::SinkWrite
        | Member::SinkAbort
        | Member::SinkClose
        | Member::SinkDrain
        | Member::SinkFinished
        | Member::SinkBackpressureFulfilled
        | Member::SinkBackpressureRejected
        | Member::NodeRead
        | Member::NodeReadResult
        | Member::NodeReadFailed
        | Member::NodeReaderClosed
        | Member::NodeReaderFailed
        | Member::NodeWritev
        | Member::NodeFinal
        | Member::NodeWritevReady
        | Member::NodeWriteDone
        | Member::NodeWritevDone
        | Member::NodeWriterClosed
        | Member::NodeWriterFailed
        | Member::NodeDestroy
        | Member::NodeDestroyDone
        | Member::NodeDestroyLater
        | Member::NodeThrowLater
        | Member::Ignore
        | Member::PumpResult
        | Member::PumpSyncValue
        | Member::PumpReady
        | Member::PumpDrained
        | Member::PumpClosed
        | Member::PumpFailed
        | Member::PumpAborted
        | Member::PumpAbortFailed => {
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
fn writev_member(c: &mut Context<'_>, member: Member, args: &[RootId]) -> Outcome {
    match member {
        Member::NodeWritev => {
            let [state] = captured(c)?;
            writev_chunks(c, state, args)
        }
        Member::NodeWritevReady => {
            let [state, captures] = captured(c)?;
            write_entries(c, state, captures)
        }
        Member::NodeWritevDone => {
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
        Member::ReadableToWeb
        | Member::ReadableFromWeb
        | Member::WritableToWeb
        | Member::WritableFromWeb
        | Member::DuplexToWeb
        | Member::DuplexFromWeb
        | Member::SourceStart
        | Member::SourcePull
        | Member::SourceCancel
        | Member::SourceData
        | Member::SourceFinished
        | Member::SinkStart
        | Member::SinkWrite
        | Member::SinkAbort
        | Member::SinkClose
        | Member::SinkDrain
        | Member::SinkFinished
        | Member::SinkBackpressureFulfilled
        | Member::SinkBackpressureRejected
        | Member::NodeRead
        | Member::NodeReadResult
        | Member::NodeReadFailed
        | Member::NodeReaderClosed
        | Member::NodeReaderFailed
        | Member::NodeWrite
        | Member::NodeFinal
        | Member::NodeWriteReady
        | Member::NodeWriteDone
        | Member::NodeWriterClosed
        | Member::NodeWriterFailed
        | Member::NodeDestroy
        | Member::NodeDestroyDone
        | Member::NodeDestroyLater
        | Member::NodeThrowLater
        | Member::Ignore
        | Member::PumpResult
        | Member::PumpSyncValue
        | Member::PumpReady
        | Member::PumpDrained
        | Member::PumpClosed
        | Member::PumpFailed
        | Member::PumpAborted
        | Member::PumpAbortFailed => {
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
fn destroy_member(c: &mut Context<'_>, member: Member, args: &[RootId]) -> Outcome {
    match member {
        Member::NodeDestroy => {
            let [state] = captured(c)?;
            let (error, callback) = (arg(c, args, 0), arg(c, args, 1));
            node_destroy(c, state, error, callback)?;
            Ok(c.undefined())
        }
        Member::NodeDestroyDone => {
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
        Member::NodeDestroyLater => {
            let [state, error] = captured(c)?;
            let node = get(c, state, NODE)?;
            destroyer(c, node, error)?;
            Ok(c.undefined())
        }
        Member::ReadableToWeb
        | Member::ReadableFromWeb
        | Member::WritableToWeb
        | Member::WritableFromWeb
        | Member::DuplexToWeb
        | Member::DuplexFromWeb
        | Member::SourceStart
        | Member::SourcePull
        | Member::SourceCancel
        | Member::SourceData
        | Member::SourceFinished
        | Member::SinkStart
        | Member::SinkWrite
        | Member::SinkAbort
        | Member::SinkClose
        | Member::SinkDrain
        | Member::SinkFinished
        | Member::SinkBackpressureFulfilled
        | Member::SinkBackpressureRejected
        | Member::NodeRead
        | Member::NodeReadResult
        | Member::NodeReadFailed
        | Member::NodeReaderClosed
        | Member::NodeReaderFailed
        | Member::NodeWrite
        | Member::NodeWritev
        | Member::NodeFinal
        | Member::NodeWriteReady
        | Member::NodeWritevReady
        | Member::NodeWriteDone
        | Member::NodeWritevDone
        | Member::NodeWriterClosed
        | Member::NodeWriterFailed
        | Member::NodeThrowLater
        | Member::Ignore
        | Member::PumpResult
        | Member::PumpSyncValue
        | Member::PumpReady
        | Member::PumpDrained
        | Member::PumpClosed
        | Member::PumpFailed
        | Member::PumpAborted
        | Member::PumpAbortFailed => {
            let [_, error] = captured(c)?;
            Err(c.throw(error))
        }
    }
}
