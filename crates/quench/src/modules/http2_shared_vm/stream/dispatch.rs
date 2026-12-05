//! Member dispatch for `http2Stream` and its server and client subclasses: `member` routes
//! each member to the group that implements it.

use super::Member::*;
use super::close::{destroy_stream, finish_close, maybe_destroy, submit_rst, user_close};
use super::construct::{client_construct, initialize, server_construct};
use super::file::{file_opened, file_stat, respond_with_fd, respond_with_file};
use super::push::{push_allowed, push_stream};
use super::respond::{additional_headers, respond};
use super::state::{
    buffered_length, destroyed, flag_value, inspect, pending, sent_headers, stream_state,
};
use super::trailers::{finish_send_trailers, send_trailers};
use super::write::{chunk_pairs, finalize, write};
use super::*;

/// The `http2Stream` member `member` of `this`, with its call's `args`.
pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let undefined = c.undefined();
    let at = Args {
        values: args,
        undefined,
    };
    let member = current::<Member>(c)?;
    match member {
        Construct | ServerConstruct | ClientConstruct => construct_member(c, this, at, member),
        BufferSize | EndAfterHeaders | SentHeaders | SentTrailers | SentInfoHeaders | Pending
        | Id | Session => read_member(c, this, member),
        HeadersSent | Aborted | HeadRequest | RstCode | State | Closed | PushAllowed => {
            state_member(c, this, member)
        }
        Write | Writev | Final | Read | SendTrailers => io_member(c, this, at, member),
        Close | Destroy | Priority | SetTimeout | OnTimeout => {
            lifecycle_member(c, this, at, member)
        }
        PushStream | Respond | RespondWithFd | RespondWithFile | AdditionalHeaders => {
            respond_member(c, this, at, member)
        }
        WriteWhenReady | FinalWhenReady | MaybeDestroy | FinishSendTrailers | FinishClose
        | SubmitRst => deferred_member(c, this, at, member),
        HeadersContinue | CallStreamClose | FileOpened | FileStat | Inspect => {
            callback_member(c, this, at, member)
        }
    }
}

/// The constructors: the `Http2Stream` base and its server and client subclasses.
fn construct_member(c: &mut Context<'_>, this: RootId, at: Args<'_>, member: Member) -> Outcome {
    match member {
        Construct => {
            let [session, options] = at.take();
            initialize(c, this, session, options)?;
            Ok(at.undefined)
        }
        ServerConstruct => server_construct(c, this, at),
        ClientConstruct => client_construct(c, this, at),
        _ => unreachable!("construct_member routes only constructors"),
    }
}

/// The reads of the stream's slots: its buffered length, headers, id and session.
fn read_member(c: &mut Context<'_>, this: RootId, member: Member) -> Outcome {
    match member {
        BufferSize => buffered_length(c, this),
        EndAfterHeaders => {
            let value = slot_truthy(c, this, Slot::EndAfterHeaders)?;
            Ok(c.boolean(value))
        }
        SentHeaders => sent_headers(c, this),
        SentTrailers => get_slot(c, this, Slot::SentTrailers),
        SentInfoHeaders => get_slot(c, this, Slot::InfoHeaders),
        Pending => {
            let is_pending = pending(c, this)?;
            Ok(c.boolean(is_pending))
        }
        Id => get_slot(c, this, Slot::Id),
        Session => get_slot(c, this, Slot::Session),
        _ => unreachable!("read_member routes only slot reads"),
    }
}

/// The stream's flags and protocol state.
fn state_member(c: &mut Context<'_>, this: RootId, member: Member) -> Outcome {
    match member {
        HeadersSent => flag_value(c, this, stream_flags::HEADERS_SENT),
        Aborted => flag_value(c, this, stream_flags::ABORTED),
        HeadRequest => flag_value(c, this, stream_flags::HEAD_REQUEST),
        Closed => flag_value(c, this, stream_flags::CLOSED),
        RstCode => get_slot(c, this, Slot::RstCode),
        State => stream_state(c, this),
        PushAllowed => {
            let allowed = push_allowed(c, this)?;
            Ok(c.boolean(allowed))
        }
        _ => unreachable!("state_member routes only flags and state"),
    }
}

/// The writable and readable sides: `_write`, `_writev`, `_final`, `_read` and trailers.
fn io_member(c: &mut Context<'_>, this: RootId, at: Args<'_>, member: Member) -> Outcome {
    match member {
        Write => {
            let [chunk, encoding, callback] = at.take();
            write(c, this, &[(chunk, encoding)], callback).map(|()| at.undefined)
        }
        Writev => {
            let [entries, callback] = at.take();
            let chunks = chunk_pairs(c, entries)?;
            write(c, this, &chunks, callback).map(|()| at.undefined)
        }
        Final => {
            let [callback] = at.take();
            finalize(c, this, callback).map(|()| at.undefined)
        }
        Read => {
            if destroyed(c, this)? {
                let null = c.null();
                call_method(c, this, "push", &[null])?;
                return Ok(at.undefined);
            }
            if !slot_truthy(c, this, Slot::DidRead)? {
                let state = get(c, this, "_readableState")?;
                put_bool(c, state, "readingMore", false)?;
                put_slot_bool(c, this, Slot::DidRead, true)?;
            }
            Ok(at.undefined)
        }
        SendTrailers => {
            let [given] = at.take();
            send_trailers(c, this, given).map(|()| at.undefined)
        }
        _ => unreachable!("io_member routes only writable and readable members"),
    }
}

/// Closing, destroying and the timeout.
fn lifecycle_member(c: &mut Context<'_>, this: RootId, at: Args<'_>, member: Member) -> Outcome {
    match member {
        Close => {
            let [code, callback] = at.take();
            user_close(c, this, code, callback).map(|()| at.undefined)
        }
        Destroy => {
            let [error, callback] = at.take();
            destroy_stream(c, this, error, callback).map(|()| at.undefined)
        }
        Priority => {
            if destroyed(c, this)? {
                return Err(throw(c, Fault::InvalidStream, &[]));
            }
            Ok(at.undefined)
        }
        SetTimeout => {
            let [msecs, callback] = at.take();
            session::set_timeout(c, this, msecs, callback)
        }
        OnTimeout => {
            if !destroyed(c, this)? {
                emit(c, this, "timeout", &[])?;
            }
            Ok(at.undefined)
        }
        _ => unreachable!("lifecycle_member routes only close, destroy and timeout"),
    }
}

/// The server's push and responses.
fn respond_member(c: &mut Context<'_>, this: RootId, at: Args<'_>, member: Member) -> Outcome {
    match member {
        PushStream => {
            let [given, options, callback] = at.take();
            push_stream(c, this, given, options, callback).map(|()| at.undefined)
        }
        Respond => {
            let [given, options] = at.take();
            respond(c, this, given, options).map(|()| at.undefined)
        }
        RespondWithFd => {
            let [fd, given, options] = at.take();
            respond_with_fd(c, this, fd, given, options).map(|()| at.undefined)
        }
        RespondWithFile => {
            let [path, given, options] = at.take();
            respond_with_file(c, this, path, given, options).map(|()| at.undefined)
        }
        AdditionalHeaders => {
            let [given] = at.take();
            additional_headers(c, this, given).map(|()| at.undefined)
        }
        _ => unreachable!("respond_member routes only responses"),
    }
}

/// The continuations a write, a `_final` or a trailer step defers until the stream is ready.
fn deferred_member(c: &mut Context<'_>, this: RootId, at: Args<'_>, member: Member) -> Outcome {
    match member {
        WriteWhenReady => {
            let [stream, chunks, callback] = captured(c)?;
            let pairs = chunk_pairs(c, chunks)?;
            write(c, stream, &pairs, callback)?;
            Ok(at.undefined)
        }
        FinalWhenReady => {
            let [stream, callback] = captured(c)?;
            finalize(c, stream, callback).map(|()| at.undefined)
        }
        MaybeDestroy => maybe_destroy(c, this, ErrorCode::NoError as u32).map(|()| at.undefined),
        FinishSendTrailers => {
            let [stream, headers] = captured(c)?;
            finish_send_trailers(c, stream, headers).map(|()| at.undefined)
        }
        FinishClose => {
            let [stream, code] = captured(c)?;
            let code = c.to_number(code)? as u32;
            finish_close(c, stream, code).map(|()| at.undefined)
        }
        SubmitRst => {
            let [stream, code] = captured(c)?;
            let code = c.to_number(code)? as u32;
            submit_rst(c, stream, code).map(|()| at.undefined)
        }
        _ => unreachable!("deferred_member routes only deferred continuations"),
    }
}

/// The listeners and callbacks the stream's host calls back into, and `util.inspect`.
fn callback_member(c: &mut Context<'_>, this: RootId, at: Args<'_>, member: Member) -> Outcome {
    match member {
        HeadersContinue => {
            let [received] = at.take();
            let status = get(c, received, headers::STATUS)?;
            if c.rooted_value(status).and_then(|value| value.as_number()) == Some(STATUS_CONTINUE) {
                emit(c, this, "continue", &[])?;
            }
            Ok(at.undefined)
        }
        CallStreamClose => {
            let [stream] = captured(c)?;
            call_method(c, stream, "close", &[])?;
            Ok(at.undefined)
        }
        FileOpened => {
            let [stream, options, headers, fd_owned] = captured(c)?;
            let [error, fd] = at.take();
            file_opened(c, stream, options, headers, fd_owned, error, fd)?;
            Ok(at.undefined)
        }
        FileStat => {
            let [stream, options, fd, headers] = captured(c)?;
            let [error, stat] = at.take();
            file_stat(c, stream, options, fd, headers, error, stat)?;
            Ok(at.undefined)
        }
        Inspect => {
            let [target] = at.take();
            inspect(c, this, target)
        }
        _ => unreachable!("callback_member routes only callbacks and inspect"),
    }
}
