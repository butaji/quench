//! `WritableStream`, `WritableStreamDefaultWriter` and `WritableStreamDefaultController`
//! (`lib/internal/webstreams/writablestream.js`).

use super::readable::field::{
    CLOSED, CLOSED_PROMISE, CONTROLLER, HIGH_WATER_MARK, QUEUE, QUEUE_SIZE, SELF, SIZE, STARTED,
    STATE, STORED_ERROR, STREAM,
};
use super::readable::{dequeue, enqueue_with_size, peek, queue_length, reset_queue};
use super::{
    Brand, ClassMember, Context, Dictionary, Done, Outcome, WebError, algorithm, arg, attach,
    callback, class, custom_inspect, deferred, dictionary, fail, flag, get, install,
    install_symbol_getter, instance, intrinsic, is_pending, is_undefined, key, list, literal,
    mark_handled, num, optional, put, put_flag, put_num, record, rejected, rejected_with,
    released_error, resolved_undefined, run_algorithm, settle_undefined, size_algorithm, slots,
    state_of, this_state, throw, upon,
};
use crate::modules::host_members::{captured, current, function, members};
use quench_runtime::{RootId, RootedError};

members!(
    Member,
    "webWritable",
    [
        Construct,
        Locked,
        Abort,
        Close,
        GetWriter,
        Inspect,
        IsErrored,
        IsWritable,
        WriterConstruct,
        WriterClosed,
        WriterDesiredSize,
        WriterReady,
        WriterAbort,
        WriterClose,
        WriterReleaseLock,
        WriterWrite,
        WriterInspect,
        ControllerConstruct,
        ControllerSignal,
        ControllerError,
        ControllerInspect,
        ErrorFunction,
        Nop,
        StartFulfilled,
        StartRejected,
        WriteFulfilled,
        WriteRejected,
        CloseFulfilled,
        CloseRejected,
        AbortFulfilled,
        AbortRejected,
    ]
);

pub(crate) use super::states::WritableState as State;

/// A writable stream's, writer's and controller's fields beyond the readable family's.
pub(crate) mod field {
    pub(crate) use crate::modules::keys::BACKPRESSURE;
    pub(crate) use crate::modules::keys::WRITER;
    pub(crate) const CLOSE_REQUEST: &str = "closeRequest";
    pub(crate) const IN_FLIGHT_WRITE: &str = "inFlightWriteRequest";
    pub(crate) const IN_FLIGHT_CLOSE: &str = "inFlightCloseRequest";
    pub(crate) const PENDING_ABORT: &str = "pendingAbortRequest";
    pub(crate) const WRITE_REQUESTS: &str = "writeRequests";
    pub(crate) const READY: &str = "ready";
    pub(crate) const WRITE: &str = "write";
    pub(crate) use crate::modules::keys::CLOSE;
    pub(crate) const ABORT: &str = "abort";
    pub(crate) const ABORT_CONTROLLER: &str = "abortController";
    pub(crate) use crate::modules::keys::PROMISE;
    pub(crate) use crate::modules::keys::REASON;
    pub(crate) const WAS_ALREADY_ERRORING: &str = "wasAlreadyErroring";
}
use field::*;
#[path = "writable/controller.rs"]
mod controller;
#[path = "writable/dispatch.rs"]
mod dispatch;
#[path = "writable/stream.rs"]
mod stream;
#[path = "writable/writer_members.rs"]
mod writer_members;

pub(crate) use controller::{create_writable, error_if_needed};
pub(crate) use dispatch::member;
pub(crate) use stream::{
    abort, close, close_queued_or_in_flight, close_with_error_propagation, is_locked, writer,
    writer_close, writer_release, writer_write,
};

pub(crate) fn state(c: &mut Context<'_>, stream: RootId) -> Result<State, RootedError> {
    Ok(State::from(num(c, stream, STATE)?))
}

fn set_state(c: &mut Context<'_>, stream: RootId, state: State) -> Done {
    put_num(c, stream, STATE, state as usize as f64)
}

fn present(c: &mut Context<'_>, object: RootId, name: &str) -> Result<bool, RootedError> {
    let value = get(c, object, name)?;
    Ok(!is_undefined(c, value))
}

fn clear(c: &mut Context<'_>, object: RootId, name: &str) -> Done {
    let undefined = c.undefined();
    put(c, object, name, undefined)
}

const STREAM_MEMBERS: [ClassMember<Member>; 4] = [
    ClassMember::Getter("locked", Member::Locked),
    ClassMember::Method("abort", Member::Abort, 0),
    ClassMember::Method("close", Member::Close, 0),
    ClassMember::Method("getWriter", Member::GetWriter, 0),
];

const WRITER_MEMBERS: [ClassMember<Member>; 7] = [
    ClassMember::Getter("closed", Member::WriterClosed),
    ClassMember::Getter("ready", Member::WriterReady),
    ClassMember::Getter("desiredSize", Member::WriterDesiredSize),
    ClassMember::Method("abort", Member::WriterAbort, 0),
    ClassMember::Method("close", Member::WriterClose, 0),
    ClassMember::Method("releaseLock", Member::WriterReleaseLock, 0),
    ClassMember::Method("write", Member::WriterWrite, 0),
];

const CONTROLLER_MEMBERS: [ClassMember<Member>; 2] = [
    ClassMember::Getter("signal", Member::ControllerSignal),
    ClassMember::Method("error", Member::ControllerError, 0),
];

pub(super) fn build(c: &mut Context<'_>, table: RootId) -> Done {
    install_stream_class(c, table)?;
    install_writer_class(c, table)?;
    install_controller_class(c, table)
}

fn install_stream_class(c: &mut Context<'_>, table: RootId) -> Done {
    let stream = class(
        c,
        Brand::WritableStream,
        Member::Construct,
        0,
        Member::Inspect,
    )?;
    let prototype = get(c, stream, "prototype")?;
    install(c, prototype, &STREAM_MEMBERS)?;
    install_symbol_getter(
        c,
        prototype,
        key::IS_ERRORED,
        Member::IsErrored,
        "get [nodejs.stream.errored]",
    )?;
    install_symbol_getter(
        c,
        prototype,
        key::IS_WRITABLE,
        Member::IsWritable,
        "get [nodejs.stream.writable]",
    )?;
    put(c, table, Brand::WritableStream.name(), stream)
}

fn install_writer_class(c: &mut Context<'_>, table: RootId) -> Done {
    let writer = class(
        c,
        Brand::Writer,
        Member::WriterConstruct,
        1,
        Member::WriterInspect,
    )?;
    let prototype = get(c, writer, "prototype")?;
    install(c, prototype, &WRITER_MEMBERS)?;
    put(c, table, Brand::Writer.name(), writer)
}

fn install_controller_class(c: &mut Context<'_>, table: RootId) -> Done {
    let controller = class(
        c,
        Brand::WritableController,
        Member::ControllerConstruct,
        0,
        Member::ControllerInspect,
    )?;
    let prototype = get(c, controller, "prototype")?;
    install(c, prototype, &CONTROLLER_MEMBERS)?;
    put(c, table, Brand::WritableController.name(), controller)
}
