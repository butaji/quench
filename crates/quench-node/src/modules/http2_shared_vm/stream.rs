//! `Http2Stream`, `ServerHttp2Stream` and `ClientHttp2Stream` (lib/internal/http2/core.js):
//! a Duplex over one protocol stream of its session's connection. Writes queue DATA in
//! the connection and complete once framed; received DATA is pushed as it arrives.

#[path = "stream/close.rs"]
mod close;
#[path = "stream/construct.rs"]
mod construct;
#[path = "stream/dispatch.rs"]
mod dispatch;
#[path = "stream/file.rs"]
mod file;
#[path = "stream/push.rs"]
mod push;
#[path = "stream/respond.rs"]
mod respond;
#[path = "stream/state.rs"]
mod state;
#[path = "stream/trailers.rs"]
mod trailers;
#[path = "stream/write.rs"]
mod write;

pub(super) use close::on_close;
pub(crate) use dispatch::member;
pub(super) use state::{destroyed, init, set_pending_request, take_pending_request, update_timer};
pub(super) use trailers::on_trailers;
pub(super) use write::write_done;

use super::connection::{server_initiated, Connection, Refusal};
use super::faults::Fault;
use super::frame::ErrorCode;
use super::headers::{self, Pseudo};
use super::hpack::Field;
use super::session::{self, PendingRequest, SessionType};
use super::{
    assert_is_object, class, closure, get_slot, handle_of, has_flag, inspect_as, number_text,
    put_slot, put_slot_bool, put_slot_number, set_flag, set_immediate, slot_number, slot_truthy,
    spread, strict_single_values, throw, types_expectation, validate_function, validate_integer,
    with_state, Class, Slot, StreamHandle, MAX_INT,
};
use crate::modules::host_members::{accessors, captured, constructor, current, members};
use crate::modules::http2_shared_vm::compat::INFORMATIONAL;
use crate::modules::http2_shared_vm::compat::STATUS_CONTINUE;
use crate::modules::http2_shared_vm::compat::STATUS_SWITCHING_PROTOCOLS;
use crate::modules::js::{
    call_method, get, is_null, is_nullish, is_undefined, put, Context, Outcome,
};
use crate::modules::stream_shared_vm::{
    emit, next_tick, on, once, put_bool, put_number, truthy_member,
};
use quench_runtime::{RootId, RootedError};

/// A stream's `kState.flags`.
pub(super) mod stream_flags {
    pub(crate) use crate::modules::http2_shared_vm::session::session_flags::CLOSED;
    pub(crate) use crate::modules::http2_shared_vm::session::session_flags::READY;
    pub(in super::super) const HEADERS_SENT: u32 = 0x4;
    pub(in super::super) const HEAD_REQUEST: u32 = 0x8;
    pub(in super::super) const ABORTED: u32 = 0x10;
    pub(in super::super) const HAS_TRAILERS: u32 = 0x20;
}

/// Whether closing a stream submits RST_STREAM (`kNoRstStream`, `kSubmitRstStream`,
/// `kForceRstStream`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RstPolicy {
    None,
    Submit,
    Force,
}

/// The statuses whose responses carry no payload.
const STATUS_NO_CONTENT: f64 = 204.0;
const STATUS_RESET_CONTENT: f64 = 205.0;
pub(crate) const STATUS_NOT_MODIFIED: f64 = 304.0;
const NO_PAYLOAD_STATUSES: [f64; 3] =
    [STATUS_NO_CONTENT, STATUS_RESET_CONTENT, STATUS_NOT_MODIFIED];
/// nghttp2's default stream weight, which `state` reports.
const DEFAULT_WEIGHT: f64 = 16.0;
/// `priority()`'s deprecation (RFC 9113 deprecated priority signals).
const PRIORITY_DEPRECATION: &str =
    "http2Stream.priority is longer supported after priority signalling was deprecated in RFC 9113";
const PRIORITY_DEPRECATION_CODE: &str = "DEP0194";
/// The chunk a file response reads its descriptor in.
const FILE_CHUNK: usize = 64 * 1024;

/// The arguments of a member call; absent ones read as `undefined`.
#[derive(Clone, Copy)]
struct Args<'a> {
    values: &'a [RootId],
    undefined: RootId,
}

impl Args<'_> {
    /// The first `N` arguments, `undefined` where absent.
    fn take<const N: usize>(self) -> [RootId; N] {
        std::array::from_fn(|index| self.values.get(index).copied().unwrap_or(self.undefined))
    }
}

members!(
    Member,
    "http2Stream",
    StreamRoute,
    {
        Construct(ConstructMember) [Construct, ServerConstruct, ClientConstruct],
        Read(ReadMember) [BufferSize, EndAfterHeaders, SentHeaders, SentTrailers, SentInfoHeaders, Pending, Id, Session],
        State(StateMember) [HeadersSent, Aborted, HeadRequest, RstCode, State, Closed, PushAllowed],
        Io(IoMember) [Write, Writev, Final, Read, SendTrailers],
        Lifecycle(LifecycleMember) [Close, Destroy, Priority, SetTimeout, OnTimeout],
        Respond(RespondMember) [PushStream, Respond, RespondWithFd, RespondWithFile, AdditionalHeaders],
        Deferred(DeferredMember) [
            /// A write or `_final` deferred until the stream has its id.
            WriteWhenReady,
            FinalWhenReady,
            /// `kMaybeDestroy`, as an `end` or `finish` listener.
            MaybeDestroy,
            /// `finishSendTrailers(stream, headersList)`.
            FinishSendTrailers,
            /// `finishCloseStream(code)` on `finish`, and its RST_STREAM on `ready`.
            FinishClose,
            SubmitRst,
        ],
        Callback(CallbackMember) [
            /// `handleHeaderContinue(headers)`.
            HeadersContinue,
            /// `callStreamClose(stream)`.
            CallStreamClose,
            /// `respondWithFile`'s `fs.open` and both responses' `fs.fstat` callbacks.
            FileOpened,
            FileStat,
            Inspect,
        ],
    }
);

pub(super) fn build(c: &mut Context<'_>) -> Result<(), RootedError> {
    let stream = build_stream(c)?;
    build_server(c, stream)?;
    build_client(c, stream)?;
    let maybe_destroy = closure(c, Member::MaybeDestroy, &[])?;
    super::set_class(c, Class::StreamMaybeDestroy, maybe_destroy)
}

/// `Http2Stream`: a Duplex whose prototype carries the stream's members.
fn build_stream(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let duplex = crate::modules::stream_shared_vm::intrinsic(c, |i| {
        i.class(crate::modules::stream_shared_vm::Class::Duplex)
    })?;
    let stream = constructor(c, Member::Construct, "Http2Stream")?;
    crate::modules::stream_shared_vm::inherit(c, stream, duplex)?;
    let prototype = get(c, stream, "prototype")?;
    build_stream_members(c, prototype)?;
    deprecate_priority(c, prototype)?;
    super::install_inspect(c, prototype, Member::Inspect)?;
    super::set_class(c, Class::Http2Stream, stream)?;
    Ok(stream)
}

/// The accessors and methods every `Http2Stream` prototype carries.
fn build_stream_members(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    accessors(
        c,
        prototype,
        &[
            ("bufferSize", Member::BufferSize, None),
            ("endAfterHeaders", Member::EndAfterHeaders, None),
            ("sentHeaders", Member::SentHeaders, None),
            ("sentTrailers", Member::SentTrailers, None),
            ("sentInfoHeaders", Member::SentInfoHeaders, None),
            ("pending", Member::Pending, None),
            ("id", Member::Id, None),
            ("session", Member::Session, None),
            ("headersSent", Member::HeadersSent, None),
            ("aborted", Member::Aborted, None),
            ("headRequest", Member::HeadRequest, None),
            ("rstCode", Member::RstCode, None),
            ("state", Member::State, None),
            ("closed", Member::Closed, None),
        ],
    )?;
    super::class_methods(
        c,
        prototype,
        &[
            ("_onTimeout", Member::OnTimeout),
            ("_write", Member::Write),
            ("_writev", Member::Writev),
            ("_final", Member::Final),
            ("_read", Member::Read),
            ("sendTrailers", Member::SendTrailers),
            ("close", Member::Close),
            ("_destroy", Member::Destroy),
        ],
    )?;
    crate::modules::host_members::methods(c, prototype, &[("setTimeout", Member::SetTimeout)])?;
    Ok(())
}

/// `priority()` is deprecated: calling it warns with `DEP0194`.
fn deprecate_priority(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let priority = crate::modules::host_members::function(c, Member::Priority, "priority", &[])?;
    let util = crate::host::shared_vm::commonjs::util_module(c)?;
    let message = c.string_rooted(PRIORITY_DEPRECATION);
    let code = c.string_rooted(PRIORITY_DEPRECATION_CODE);
    let priority = call_method(c, util, "deprecate", &[priority, message, code])?;
    put(c, prototype, "priority", priority)?;
    Ok(())
}

/// `ServerHttp2Stream`: the stream of a received request, with its push and response members.
fn build_server(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    let server = constructor(c, Member::ServerConstruct, "ServerHttp2Stream")?;
    crate::modules::stream_shared_vm::inherit(c, server, stream)?;
    let prototype = get(c, server, "prototype")?;
    accessors(c, prototype, &[("pushAllowed", Member::PushAllowed, None)])?;
    super::class_methods(
        c,
        prototype,
        &[
            ("pushStream", Member::PushStream),
            ("respond", Member::Respond),
            ("respondWithFD", Member::RespondWithFd),
            ("respondWithFile", Member::RespondWithFile),
            ("additionalHeaders", Member::AdditionalHeaders),
        ],
    )?;
    super::set_class(c, Class::ServerHttp2Stream, server)
}

/// `ClientHttp2Stream`: the stream of an outgoing request.
fn build_client(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    let client = constructor(c, Member::ClientConstruct, "ClientHttp2Stream")?;
    crate::modules::stream_shared_vm::inherit(c, client, stream)?;
    super::set_class(c, Class::ClientHttp2Stream, client)
}
