//! Readable byte streams: `ReadableByteStreamController`, `ReadableStreamBYOBReader`,
//! `ReadableStreamBYOBRequest`, their pull-into descriptors and the byte-stream tee.

use super::readable::field::{
    CANCEL, CLOSE_REQUESTED, CONTROLLER, HIGH_WATER_MARK, PROMISE, PULL, PULL_AGAIN, PULLING,
    QUEUE, QUEUE_SIZE, REQUESTS, SELF, STARTED, STREAM,
};
use super::readable::{
    self, Fulfillment, ReadSteps, State, add_request, cancel, desired_size_value,
    fulfill_request, has_byob_reader, has_default_reader, new_request, queued_requests,
    reset_queue, state,
};
use super::readable::{request, tee};
use super::{
    Brand, ClassMember, Context, Dictionary, Done, Outcome, WebError, algorithm, arg,
    buffer_length, callback, construct_view, copy_bytes, create_error, custom_inspect, deferred,
    dictionary, flag, get, instance, is_detached, is_undefined, key, list, literal, num, optional,
    put, put_flag, put_num, record, resolved_undefined, run_algorithm, slice, slots, this_state,
    throw, transfer, uint8_view, upon, view_parts,
};
use crate::modules::host_members::{captured, current, function, members};
use crate::modules::webstreams_shared_vm::publish_class;
use quench_runtime::{RootId, RootedError};

#[path = "byte/byob_read.rs"]
mod byob_read;
#[path = "byte/controller.rs"]
mod controller;
#[path = "byte/queue.rs"]
mod queue;
#[path = "byte/setup.rs"]
mod setup;
#[path = "byte/tee_steps.rs"]
mod tee_steps;

use byob_read::*;
pub(crate) use controller::*;
pub(crate) use queue::*;
pub(crate) use setup::*;
pub(crate) use tee_steps::*;

members!(
    Member,
    "webByteStream",
    [
        ControllerConstruct,
        ByobRequestGetter,
        DesiredSize,
        Close,
        Enqueue,
        Error,
        ControllerInspect,
        RequestConstruct,
        RequestView,
        Respond,
        RespondWithNewView,
        RequestInspect,
        ReaderConstruct,
        ReaderRead,
        ReaderReleaseLock,
        ReaderClosed,
        ReaderCancel,
        ReaderInspect,
        StartFulfilled,
        StartRejected,
        PullFulfilled,
        PullRejected,
        TeePull1,
        TeePull2,
        TeeCancel1,
        TeeCancel2,
        TeeChunk,
        TeeReaderError,
    ]
);

/// A byte controller's fields beyond the default controller's.
pub(crate) mod field {
    /// Set on byte controllers only.
    pub(crate) const BYTE: &str = "byte";
    pub(crate) const BYOB_REQUEST: &str = "byobRequest";
    pub(crate) const PENDING: &str = "pendingPullIntos";
    pub(crate) const AUTO_ALLOCATE: &str = "autoAllocateChunkSize";
    pub(crate) const VIEW: &str = "view";
}
use field::*;

/// A pull-into descriptor's fields.
mod desc {
    pub(super) const BUFFER: &str = "buffer";
    pub(super) const BUFFER_BYTE_LENGTH: &str = "bufferByteLength";
    pub(super) const BYTE_OFFSET: &str = "byteOffset";
    pub(super) const BYTE_LENGTH: &str = "byteLength";
    pub(super) const BYTES_FILLED: &str = "bytesFilled";
    pub(super) const MINIMUM_FILL: &str = "minimumFill";
    pub(super) const ELEMENT_SIZE: &str = "elementSize";
    pub(super) const CTOR: &str = "ctor";
    pub(crate) use crate::modules::keys::TYPE;
}

/// What a pull-into descriptor fills.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PullInto {
    /// A default reader's read, into an auto-allocated buffer.
    Default,
    /// A BYOB reader's read.
    Byob,
    /// A BYOB read whose reader was released.
    None,
}

impl PullInto {
    fn from(value: f64) -> Self {
        match value as u8 {
            0 => Self::Default,
            1 => Self::Byob,
            _ => Self::None,
        }
    }
}

fn kind(c: &mut Context<'_>, descriptor: RootId) -> Result<PullInto, RootedError> {
    Ok(PullInto::from(num(c, descriptor, desc::TYPE)?))
}

fn set_kind(c: &mut Context<'_>, descriptor: RootId, kind: PullInto) -> Done {
    put_num(c, descriptor, desc::TYPE, kind as usize as f64)
}

fn size(c: &mut Context<'_>, object: RootId, name: &str) -> Result<usize, RootedError> {
    Ok(num(c, object, name)? as usize)
}

fn put_size(c: &mut Context<'_>, object: RootId, name: &str, value: usize) -> Done {
    put_num(c, object, name, value as f64)
}

/// The elements of the queue: `{ buffer, byteOffset, byteLength }`.
fn chunk_record(c: &mut Context<'_>, buffer: RootId, offset: usize, length: usize) -> Outcome {
    let entry = record(c, &[desc::BUFFER], &[buffer])?;
    put_size(c, entry, desc::BYTE_OFFSET, offset)?;
    put_size(c, entry, desc::BYTE_LENGTH, length)?;
    Ok(entry)
}

// ---- Classes

const CONTROLLER_MEMBERS: [ClassMember<Member>; 5] = [
    ClassMember::Getter("byobRequest", Member::ByobRequestGetter),
    ClassMember::Getter("desiredSize", Member::DesiredSize),
    ClassMember::Method("close", Member::Close, 0),
    ClassMember::Method("enqueue", Member::Enqueue, 1),
    ClassMember::Method("error", Member::Error, 0),
];

const REQUEST_MEMBERS: [ClassMember<Member>; 3] = [
    ClassMember::Getter("view", Member::RequestView),
    ClassMember::Method("respond", Member::Respond, 1),
    ClassMember::Method("respondWithNewView", Member::RespondWithNewView, 1),
];

const READER_MEMBERS: [ClassMember<Member>; 4] = [
    ClassMember::Getter("closed", Member::ReaderClosed),
    ClassMember::Method("read", Member::ReaderRead, 1),
    ClassMember::Method("releaseLock", Member::ReaderReleaseLock, 0),
    ClassMember::Method("cancel", Member::ReaderCancel, 0),
];

pub(super) fn build(c: &mut Context<'_>, table: RootId) -> Done {
    for (brand, construct, inspect, length, members) in [
        (
            Brand::ByteController,
            Member::ControllerConstruct,
            Member::ControllerInspect,
            0,
            &CONTROLLER_MEMBERS[..],
        ),
        (
            Brand::ByobRequest,
            Member::RequestConstruct,
            Member::RequestInspect,
            0,
            &REQUEST_MEMBERS[..],
        ),
        (
            Brand::ByobReader,
            Member::ReaderConstruct,
            Member::ReaderInspect,
            1,
            &READER_MEMBERS[..],
        ),
    ] {
        publish_class(c, table, brand, (construct, length, inspect), members)?;
    }
    Ok(())
}

fn controller_of(c: &mut Context<'_>, this: RootId) -> Outcome {
    this_state(c, this, Brand::ByteController)
}

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let member: Member = current(c)?;
    match member {
        Member::ControllerConstruct | Member::RequestConstruct => construct_illegal(c, member),
        Member::ReaderConstruct => reader_construct(c, this, args),
        Member::ByobRequestGetter
        | Member::DesiredSize
        | Member::Close
        | Member::Enqueue
        | Member::Error
        | Member::ControllerInspect => controller_member(c, this, args, member),
        Member::RequestView
        | Member::Respond
        | Member::RespondWithNewView
        | Member::RequestInspect => request_member(c, this, args, member),
        Member::ReaderRead
        | Member::ReaderReleaseLock
        | Member::ReaderClosed
        | Member::ReaderCancel
        | Member::ReaderInspect => reader_member(c, this, args, member),
        Member::StartFulfilled
        | Member::StartRejected
        | Member::PullFulfilled
        | Member::PullRejected => source_member(c, args, member),
        Member::TeePull1
        | Member::TeePull2
        | Member::TeeCancel1
        | Member::TeeCancel2
        | Member::TeeChunk
        | Member::TeeReaderError => tee_member(c, args, member),
    }
}

/// `new ReadableByteStreamController()` and `new ReadableStreamBYOBRequest()`: illegal.
fn construct_illegal(c: &mut Context<'_>, member: Member) -> Outcome {
    let brand = if member == Member::ControllerConstruct {
        Brand::ByteController
    } else {
        Brand::ByobRequest
    };
    crate::modules::util_shared_vm::require_new(c, brand.name(), None)?;
    Err(throw(c, WebError::IllegalConstructor))
}

fn reader_construct(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    crate::modules::util_shared_vm::require_new(c, Brand::ByobReader.name(), None)?;
    let stream = arg(c, args, 0);
    readable::construct_byob_reader(c, this, stream)?;
    Ok(c.undefined())
}

/// The byte controller's accessors and methods.
fn controller_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    match member {
        Member::ByobRequestGetter => {
            let controller = controller_of(c, this)?;
            byob_request(c, controller)
        }
        Member::DesiredSize => {
            let controller = controller_of(c, this)?;
            desired_size_value(c, controller)
        }
        Member::Close => close_method(c, this),
        Member::Enqueue => enqueue_method(c, this, args),
        Member::Error => {
            let controller = controller_of(c, this)?;
            let failure = arg(c, args, 0);
            error(c, controller, failure)?;
            Ok(c.undefined())
        }
        Member::ControllerConstruct
        | Member::ControllerInspect
        | Member::RequestConstruct
        | Member::RequestView
        | Member::Respond
        | Member::RespondWithNewView
        | Member::RequestInspect
        | Member::ReaderConstruct
        | Member::ReaderRead
        | Member::ReaderReleaseLock
        | Member::ReaderClosed
        | Member::ReaderCancel
        | Member::ReaderInspect
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::PullFulfilled
        | Member::PullRejected
        | Member::TeePull1
        | Member::TeePull2
        | Member::TeeCancel1
        | Member::TeeCancel2
        | Member::TeeChunk
        | Member::TeeReaderError => inspect_controller(c, this, args),
    }
}

/// `ReadableByteStreamController.prototype.close()`.
fn close_method(c: &mut Context<'_>, this: RootId) -> Outcome {
    let controller = controller_of(c, this)?;
    if flag(c, controller, CLOSE_REQUESTED)? {
        return Err(throw(
            c,
            WebError::InvalidState("Controller is already closed"),
        ));
    }
    let stream = stream_of(c, controller)?;
    if state(c, stream)? != State::Readable {
        return Err(throw(
            c,
            WebError::InvalidState("ReadableStream is already closed"),
        ));
    }
    close(c, controller)?;
    Ok(c.undefined())
}

/// `ReadableByteStreamController.prototype.enqueue(chunk)`.
fn enqueue_method(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let controller = controller_of(c, this)?;
    let chunk = arg(c, args, 0);
    let parts = validate_view(c, chunk, "buffer")?;
    let buffer_byte_length = buffer_length(c, parts.buffer);
    if parts.length == 0 || buffer_byte_length == 0 {
        return Err(throw(
            c,
            WebError::InvalidState("chunk ArrayBuffer is zero-length or detached"),
        ));
    }
    if flag(c, controller, CLOSE_REQUESTED)? {
        return Err(throw(
            c,
            WebError::InvalidState("Controller is already closed"),
        ));
    }
    let stream = stream_of(c, controller)?;
    if state(c, stream)? != State::Readable {
        return Err(throw(
            c,
            WebError::InvalidState("ReadableStream is already closed"),
        ));
    }
    enqueue(c, controller, chunk)?;
    Ok(c.undefined())
}

fn inspect_controller(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    controller_of(c, this)?;
    let data = c.object_rooted()?;
    custom_inspect(c, this, Brand::ByteController.name(), data, args)
}

/// The BYOB request's accessors and methods.
fn request_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::RequestView => {
            let request = this_state(c, this, Brand::ByobRequest)?;
            get(c, request, VIEW)
        }
        Member::Respond => respond_method(c, this, args),
        Member::RespondWithNewView => respond_with_new_view_method(c, this, args),
        Member::ControllerConstruct
        | Member::ByobRequestGetter
        | Member::DesiredSize
        | Member::Close
        | Member::Enqueue
        | Member::Error
        | Member::ControllerInspect
        | Member::RequestConstruct
        | Member::RequestInspect
        | Member::ReaderConstruct
        | Member::ReaderRead
        | Member::ReaderReleaseLock
        | Member::ReaderClosed
        | Member::ReaderCancel
        | Member::ReaderInspect
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::PullFulfilled
        | Member::PullRejected
        | Member::TeePull1
        | Member::TeePull2
        | Member::TeeCancel1
        | Member::TeeCancel2
        | Member::TeeChunk
        | Member::TeeReaderError => inspect_request(c, this, args),
    }
}

/// `ReadableStreamBYOBRequest.prototype.respond(bytesWritten)`.
fn respond_method(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let request = this_state(c, this, Brand::ByobRequest)?;
    let controller = get(c, request, CONTROLLER)?;
    if is_undefined(c, controller) {
        return Err(throw(
            c,
            WebError::InvalidState("This BYOB request has been invalidated"),
        ));
    }
    let view = get(c, request, VIEW)?;
    if let Some(parts) = view_parts(c, view)? {
        if is_detached(c, parts.buffer)? {
            return Err(throw(
                c,
                WebError::InvalidState("Viewed ArrayBuffer is detached"),
            ));
        }
    }
    let written = arg(c, args, 0);
    respond(c, controller, written)?;
    Ok(c.undefined())
}

/// `ReadableStreamBYOBRequest.prototype.respondWithNewView(view)`.
fn respond_with_new_view_method(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let request = this_state(c, this, Brand::ByobRequest)?;
    let controller = get(c, request, CONTROLLER)?;
    if is_undefined(c, controller) {
        return Err(throw(
            c,
            WebError::InvalidState("This BYOB request has been invalidated"),
        ));
    }
    let view = arg(c, args, 0);
    let parts = validate_view(c, view, "view")?;
    if is_detached(c, parts.buffer)? {
        return Err(throw(
            c,
            WebError::InvalidState("Viewed ArrayBuffer is detached"),
        ));
    }
    respond_with_new_view(c, controller, view)?;
    Ok(c.undefined())
}

fn inspect_request(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let request = this_state(c, this, Brand::ByobRequest)?;
    let view = get(c, request, VIEW)?;
    let controller = get(c, request, CONTROLLER)?;
    let controller = if is_undefined(c, controller) {
        controller
    } else {
        get(c, controller, SELF)?
    };
    let data = literal(c, &["view", "controller"], &[view, controller])?;
    custom_inspect(c, this, Brand::ByobRequest.name(), data, args)
}

/// The BYOB reader's methods.
fn reader_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::ReaderRead => reader_read(c, this, args),
        Member::ReaderReleaseLock => readable::reader_release_lock(c, this, Brand::ByobReader),
        Member::ReaderClosed => readable::reader_closed(c, this, Brand::ByobReader),
        Member::ReaderCancel => {
            let reason = arg(c, args, 0);
            readable::reader_cancel(c, this, Brand::ByobReader, reason)
        }
        Member::ControllerConstruct
        | Member::ByobRequestGetter
        | Member::DesiredSize
        | Member::Close
        | Member::Enqueue
        | Member::Error
        | Member::ControllerInspect
        | Member::RequestConstruct
        | Member::RequestView
        | Member::Respond
        | Member::RespondWithNewView
        | Member::RequestInspect
        | Member::ReaderConstruct
        | Member::ReaderInspect
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::PullFulfilled
        | Member::PullRejected
        | Member::TeePull1
        | Member::TeePull2
        | Member::TeeCancel1
        | Member::TeeCancel2
        | Member::TeeChunk
        | Member::TeeReaderError => readable::reader_inspect(
            c,
            this,
            Brand::ByobReader,
            &["stream", "readIntoRequests", "close"],
            args,
        ),
    }
}

/// The internal steps of the source's start and pull promises.
fn source_member(c: &mut Context<'_>, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::StartFulfilled => {
            let [controller] = captured(c)?;
            put_flag(c, controller, STARTED, true)?;
            call_pull_if_needed(c, controller)?;
            Ok(c.undefined())
        }
        Member::StartRejected | Member::PullRejected => {
            let [controller] = captured(c)?;
            let failure = arg(c, args, 0);
            error(c, controller, failure)?;
            Ok(c.undefined())
        }
        Member::ControllerConstruct
        | Member::ByobRequestGetter
        | Member::DesiredSize
        | Member::Close
        | Member::Enqueue
        | Member::Error
        | Member::ControllerInspect
        | Member::RequestConstruct
        | Member::RequestView
        | Member::Respond
        | Member::RespondWithNewView
        | Member::RequestInspect
        | Member::ReaderConstruct
        | Member::ReaderRead
        | Member::ReaderReleaseLock
        | Member::ReaderClosed
        | Member::ReaderCancel
        | Member::ReaderInspect
        | Member::PullFulfilled
        | Member::TeePull1
        | Member::TeePull2
        | Member::TeeCancel1
        | Member::TeeCancel2
        | Member::TeeChunk
        | Member::TeeReaderError => {
            let [controller] = captured(c)?;
            put_flag(c, controller, PULLING, false)?;
            if flag(c, controller, PULL_AGAIN)? {
                put_flag(c, controller, PULL_AGAIN, false)?;
                call_pull_if_needed(c, controller)?;
            }
            Ok(c.undefined())
        }
    }
}

/// The steps of a byte tee's branches and reader.
fn tee_member(c: &mut Context<'_>, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::TeePull1 | Member::TeePull2 => {
            let [tee] = captured(c)?;
            tee_pull(c, tee, member == Member::TeePull2)
        }
        Member::TeeCancel1 | Member::TeeCancel2 => {
            let [tee] = captured(c)?;
            let reason = arg(c, args, 0);
            tee_cancel(c, tee, reason, member == Member::TeeCancel2)
        }
        Member::TeeChunk => {
            let [request, chunk] = captured(c)?;
            tee_chunk_task(c, request, chunk)?;
            Ok(c.undefined())
        }
        Member::ControllerConstruct
        | Member::ByobRequestGetter
        | Member::DesiredSize
        | Member::Close
        | Member::Enqueue
        | Member::Error
        | Member::ControllerInspect
        | Member::RequestConstruct
        | Member::RequestView
        | Member::Respond
        | Member::RespondWithNewView
        | Member::RequestInspect
        | Member::ReaderConstruct
        | Member::ReaderRead
        | Member::ReaderReleaseLock
        | Member::ReaderClosed
        | Member::ReaderCancel
        | Member::ReaderInspect
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::PullFulfilled
        | Member::PullRejected
        | Member::TeeReaderError => tee_reader_error(c, args),
    }
}

/// The tee's reader errored: while it is still the tee's reader, both branches error.
fn tee_reader_error(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let [tee, reader] = captured(c)?;
    let current_reader = get(c, tee, tee::READER)?;
    if !super::same(c, current_reader, reader)? {
        return Ok(c.undefined());
    }
    let failure = arg(c, args, 0);
    for branch in [false, true] {
        let controller = branch_controller(c, tee, branch)?;
        error(c, controller, failure)?;
    }
    if !canceled(c, tee, false)? || !canceled(c, tee, true)? {
        let undefined = c.undefined();
        readable::resolve_cancel(c, tee, undefined)?;
    }
    Ok(c.undefined())
}
