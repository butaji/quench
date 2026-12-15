//! Member dispatch for `http2Stream` and its server and client subclasses: `StreamGroup::of`
//! classifies each member into the group that implements it, and `member` routes the call there.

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
use crate::modules::host_member_groups::member_groups;

member_groups! {
    enum StreamGroup for Member {
        Construct(ConstructMember) => [Construct, ServerConstruct, ClientConstruct],
        Read(ReadMember) => [
            BufferSize, EndAfterHeaders, SentHeaders, SentTrailers, SentInfoHeaders, Pending, Id,
            Session,
        ],
        State(StateMember) => [HeadersSent, Aborted, HeadRequest, RstCode, State, Closed, PushAllowed],
        Io(IoMember) => [Write, Writev, Final, Read, SendTrailers],
        Lifecycle(LifecycleMember) => [Close, Destroy, Priority, SetTimeout, OnTimeout],
        Respond(RespondMember) => [PushStream, Respond, RespondWithFd, RespondWithFile, AdditionalHeaders],
        Deferred(DeferredMember) => [
            WriteWhenReady, FinalWhenReady, MaybeDestroy, FinishSendTrailers, FinishClose, SubmitRst,
        ],
        Callback(CallbackMember) => [HeadersContinue, CallStreamClose, FileOpened, FileStat, Inspect],
    }
}

/// The `http2Stream` member `member` of `this`, with its call's `args`.
pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let undefined = c.undefined();
    let at = Args {
        values: args,
        undefined,
    };
    match StreamGroup::of(current::<Member>(c)?) {
        StreamGroup::Construct(member) => construct_member(c, this, at, member),
        StreamGroup::Read(member) => read_member(c, this, member),
        StreamGroup::State(member) => state_member(c, this, member),
        StreamGroup::Io(member) => io_member(c, this, at, member),
        StreamGroup::Lifecycle(member) => lifecycle_member(c, this, at, member),
        StreamGroup::Respond(member) => respond_member(c, this, at, member),
        StreamGroup::Deferred(member) => deferred_member(c, this, at, member),
        StreamGroup::Callback(member) => callback_member(c, this, at, member),
    }
}

/// The constructors: the `Http2Stream` base and its server and client subclasses.
fn construct_member(c: &mut Context<'_>, this: RootId, at: Args<'_>, member: ConstructMember) -> Outcome {
    match member {
        ConstructMember::Construct => {
            let [session, options] = at.take();
            initialize(c, this, session, options)?;
            Ok(at.undefined)
        }
        ConstructMember::ServerConstruct => server_construct(c, this, at),
        ConstructMember::ClientConstruct => client_construct(c, this, at),
    }
}

/// The reads of the stream's slots: its buffered length, headers, id and session.
fn read_member(c: &mut Context<'_>, this: RootId, member: ReadMember) -> Outcome {
    match member {
        ReadMember::BufferSize => buffered_length(c, this),
        ReadMember::EndAfterHeaders => {
            let value = slot_truthy(c, this, Slot::EndAfterHeaders)?;
            Ok(c.boolean(value))
        }
        ReadMember::SentHeaders => sent_headers(c, this),
        ReadMember::SentTrailers => get_slot(c, this, Slot::SentTrailers),
        ReadMember::SentInfoHeaders => get_slot(c, this, Slot::InfoHeaders),
        ReadMember::Pending => {
            let is_pending = pending(c, this)?;
            Ok(c.boolean(is_pending))
        }
        ReadMember::Id => get_slot(c, this, Slot::Id),
        ReadMember::Session => get_slot(c, this, Slot::Session),
    }
}

/// The stream's flags and protocol state.
fn state_member(c: &mut Context<'_>, this: RootId, member: StateMember) -> Outcome {
    match member {
        StateMember::HeadersSent => flag_value(c, this, stream_flags::HEADERS_SENT),
        StateMember::Aborted => flag_value(c, this, stream_flags::ABORTED),
        StateMember::HeadRequest => flag_value(c, this, stream_flags::HEAD_REQUEST),
        StateMember::Closed => flag_value(c, this, stream_flags::CLOSED),
        StateMember::RstCode => get_slot(c, this, Slot::RstCode),
        StateMember::State => stream_state(c, this),
        StateMember::PushAllowed => {
            let allowed = push_allowed(c, this)?;
            Ok(c.boolean(allowed))
        }
    }
}

/// The writable and readable sides: `_write`, `_writev`, `_final`, `_read` and trailers.
fn io_member(c: &mut Context<'_>, this: RootId, at: Args<'_>, member: IoMember) -> Outcome {
    match member {
        IoMember::Write => {
            let [chunk, encoding, callback] = at.take();
            write(c, this, &[(chunk, encoding)], callback).map(|()| at.undefined)
        }
        IoMember::Writev => {
            let [entries, callback] = at.take();
            let chunks = chunk_pairs(c, entries)?;
            write(c, this, &chunks, callback).map(|()| at.undefined)
        }
        IoMember::Final => {
            let [callback] = at.take();
            finalize(c, this, callback).map(|()| at.undefined)
        }
        IoMember::Read => {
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
        IoMember::SendTrailers => {
            let [given] = at.take();
            send_trailers(c, this, given).map(|()| at.undefined)
        }
    }
}

/// Closing, destroying and the timeout.
fn lifecycle_member(c: &mut Context<'_>, this: RootId, at: Args<'_>, member: LifecycleMember) -> Outcome {
    match member {
        LifecycleMember::Close => {
            let [code, callback] = at.take();
            user_close(c, this, code, callback).map(|()| at.undefined)
        }
        LifecycleMember::Destroy => {
            let [error, callback] = at.take();
            destroy_stream(c, this, error, callback).map(|()| at.undefined)
        }
        LifecycleMember::Priority => {
            if destroyed(c, this)? {
                return Err(throw(c, Fault::InvalidStream, &[]));
            }
            Ok(at.undefined)
        }
        LifecycleMember::SetTimeout => {
            let [msecs, callback] = at.take();
            session::set_timeout(c, this, msecs, callback)
        }
        LifecycleMember::OnTimeout => {
            if !destroyed(c, this)? {
                emit(c, this, "timeout", &[])?;
            }
            Ok(at.undefined)
        }
    }
}

/// The server's push and responses.
fn respond_member(c: &mut Context<'_>, this: RootId, at: Args<'_>, member: RespondMember) -> Outcome {
    match member {
        RespondMember::PushStream => {
            let [given, options, callback] = at.take();
            push_stream(c, this, given, options, callback).map(|()| at.undefined)
        }
        RespondMember::Respond => {
            let [given, options] = at.take();
            respond(c, this, given, options).map(|()| at.undefined)
        }
        RespondMember::RespondWithFd => {
            let [fd, given, options] = at.take();
            respond_with_fd(c, this, fd, given, options).map(|()| at.undefined)
        }
        RespondMember::RespondWithFile => {
            let [path, given, options] = at.take();
            respond_with_file(c, this, path, given, options).map(|()| at.undefined)
        }
        RespondMember::AdditionalHeaders => {
            let [given] = at.take();
            additional_headers(c, this, given).map(|()| at.undefined)
        }
    }
}

/// The continuations a write, a `_final` or a trailer step defers until the stream is ready.
fn deferred_member(c: &mut Context<'_>, this: RootId, at: Args<'_>, member: DeferredMember) -> Outcome {
    match member {
        DeferredMember::WriteWhenReady => {
            let [stream, chunks, callback] = captured(c)?;
            let pairs = chunk_pairs(c, chunks)?;
            write(c, stream, &pairs, callback)?;
            Ok(at.undefined)
        }
        DeferredMember::FinalWhenReady => {
            let [stream, callback] = captured(c)?;
            finalize(c, stream, callback).map(|()| at.undefined)
        }
        DeferredMember::MaybeDestroy => maybe_destroy(c, this, ErrorCode::NoError as u32).map(|()| at.undefined),
        DeferredMember::FinishSendTrailers => {
            let [stream, headers] = captured(c)?;
            finish_send_trailers(c, stream, headers).map(|()| at.undefined)
        }
        DeferredMember::FinishClose => {
            let [stream, code] = captured(c)?;
            let code = c.to_number(code)? as u32;
            finish_close(c, stream, code).map(|()| at.undefined)
        }
        DeferredMember::SubmitRst => {
            let [stream, code] = captured(c)?;
            let code = c.to_number(code)? as u32;
            submit_rst(c, stream, code).map(|()| at.undefined)
        }
    }
}

/// The listeners and callbacks the stream's host calls back into, and `util.inspect`.
fn callback_member(c: &mut Context<'_>, this: RootId, at: Args<'_>, member: CallbackMember) -> Outcome {
    match member {
        CallbackMember::HeadersContinue => {
            let [received] = at.take();
            let status = get(c, received, headers::STATUS)?;
            if c.rooted_value(status).and_then(|value| value.as_number()) == Some(STATUS_CONTINUE) {
                emit(c, this, "continue", &[])?;
            }
            Ok(at.undefined)
        }
        CallbackMember::CallStreamClose => {
            let [stream] = captured(c)?;
            call_method(c, stream, "close", &[])?;
            Ok(at.undefined)
        }
        CallbackMember::FileOpened => {
            let [stream, options, headers, fd_owned] = captured(c)?;
            let [error, fd] = at.take();
            file_opened(c, stream, options, headers, fd_owned, error, fd)?;
            Ok(at.undefined)
        }
        CallbackMember::FileStat => {
            let [stream, options, fd, headers] = captured(c)?;
            let [error, stat] = at.take();
            file_stat(c, stream, options, fd, headers, error, stat)?;
            Ok(at.undefined)
        }
        CallbackMember::Inspect => {
            let [target] = at.take();
            inspect(c, this, target)
        }
    }
}
