//! `TransformStream`'s host members: the class members, the controller's members, the sink and
//! source algorithms, and the reactions that settle their promises.

use super::*;
use crate::modules::host_members::{captured, current};

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let member: Member = current(c)?;
    match member {
        Member::Construct
        | Member::Readable
        | Member::Writable
        | Member::Inspect
        | Member::ControllerConstruct => class_member(c, this, args, member),
        Member::DesiredSize
        | Member::Enqueue
        | Member::Error
        | Member::Terminate
        | Member::ControllerInspect => controller_member(c, this, args, member),
        Member::SinkWrite
        | Member::SinkClose
        | Member::SinkAbort
        | Member::SourcePull
        | Member::SourceCancel
        | Member::BackpressureChanged => sink_member(c, args, member),
        Member::TransformFulfilled | Member::TransformRejected | Member::DefaultTransform => {
            transform_member(c, args, member)
        }
        Member::FinishFulfilled
        | Member::FinishRejected
        | Member::CancelFulfilled
        | Member::CancelRejected => finish_member(c, args, member),
    }
}

fn class_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::Construct => {
            crate::modules::util_shared_vm::require_new(c, Brand::TransformStream.name(), None)?;
            construct(c, this, args)
        }
        Member::Readable | Member::Writable => {
            let stream = this_state(c, this, Brand::TransformStream)?;
            side(c, stream, member == Member::Readable)
        }
        Member::Inspect => {
            let stream = this_state(c, this, Brand::TransformStream)?;
            let readable = side(c, stream, true)?;
            let writable = side(c, stream, false)?;
            let backpressure = get(c, stream, BACKPRESSURE)?;
            let data = literal(
                c,
                &["readable", "writable", "backpressure"],
                &[readable, writable, backpressure],
            )?;
            custom_inspect(c, this, Brand::TransformStream.name(), data, args)
        }
        Member::ControllerConstruct => {
            crate::modules::util_shared_vm::require_new(c, Brand::TransformController.name(), None)?;
            Err(throw(c, WebError::IllegalConstructor))
        }
        Member::DesiredSize
        | Member::Enqueue
        | Member::Error
        | Member::Terminate
        | Member::ControllerInspect
        | Member::SinkWrite
        | Member::SinkClose
        | Member::SinkAbort
        | Member::SourcePull
        | Member::SourceCancel
        | Member::BackpressureChanged
        | Member::TransformFulfilled
        | Member::TransformRejected
        | Member::DefaultTransform
        | Member::FinishFulfilled
        | Member::FinishRejected
        | Member::CancelFulfilled
        | Member::CancelRejected => unreachable!("routed to the class members"),
    }
}

fn controller_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    let controller = this_state(c, this, Brand::TransformController)?;
    match member {
        Member::DesiredSize => {
            let stream = get(c, controller, STREAM)?;
            let readable_controller = readable_controller(c, stream)?;
            readable::desired_size_value(c, readable_controller)
        }
        Member::Enqueue => {
            let chunk = arg(c, args, 0);
            enqueue(c, controller, chunk)?;
            Ok(c.undefined())
        }
        Member::Error => {
            let stream = get(c, controller, STREAM)?;
            let reason = arg(c, args, 0);
            error(c, stream, reason)?;
            Ok(c.undefined())
        }
        Member::Terminate => {
            terminate(c, controller)?;
            Ok(c.undefined())
        }
        Member::ControllerInspect => {
            let stream = get(c, controller, STREAM)?;
            let stream = get(c, stream, SELF)?;
            let data = literal(c, &["stream"], &[stream])?;
            custom_inspect(c, this, Brand::TransformController.name(), data, args)
        }
        Member::Construct
        | Member::Readable
        | Member::Writable
        | Member::Inspect
        | Member::ControllerConstruct
        | Member::SinkWrite
        | Member::SinkClose
        | Member::SinkAbort
        | Member::SourcePull
        | Member::SourceCancel
        | Member::BackpressureChanged
        | Member::TransformFulfilled
        | Member::TransformRejected
        | Member::DefaultTransform
        | Member::FinishFulfilled
        | Member::FinishRejected
        | Member::CancelFulfilled
        | Member::CancelRejected => unreachable!("routed to the controller members"),
    }
}

fn sink_member(c: &mut Context<'_>, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::SinkWrite => {
            let [stream] = captured(c)?;
            let chunk = arg(c, args, 0);
            sink_write(c, stream, chunk)
        }
        Member::SinkClose => {
            let [stream] = captured(c)?;
            let undefined = c.undefined();
            finish(c, stream, Finish::Close, undefined)
        }
        Member::SinkAbort => {
            let [stream] = captured(c)?;
            let reason = arg(c, args, 0);
            sink_abort(c, stream, reason)
        }
        Member::SourcePull => {
            let [stream] = captured(c)?;
            source_pull(c, stream)
        }
        Member::SourceCancel => {
            let [stream] = captured(c)?;
            let reason = arg(c, args, 0);
            source_cancel(c, stream, reason)
        }
        Member::BackpressureChanged => {
            let [stream, controller, chunk] = captured(c)?;
            backpressure_changed(c, stream, controller, chunk)
        }
        Member::Construct
        | Member::Readable
        | Member::Writable
        | Member::Inspect
        | Member::ControllerConstruct
        | Member::DesiredSize
        | Member::Enqueue
        | Member::Error
        | Member::Terminate
        | Member::ControllerInspect
        | Member::TransformFulfilled
        | Member::TransformRejected
        | Member::DefaultTransform
        | Member::FinishFulfilled
        | Member::FinishRejected
        | Member::CancelFulfilled
        | Member::CancelRejected => unreachable!("routed to the sink and source members"),
    }
}

/// The writable side erroring while backpressure is released throws its stored error.
fn backpressure_changed(
    c: &mut Context<'_>,
    stream: RootId,
    controller: RootId,
    chunk: RootId,
) -> Outcome {
    let writable = get(c, stream, WRITABLE)?;
    if writable::state(c, writable)? == writable::State::Erroring {
        let stored = get(c, writable, STORED_ERROR)?;
        return Err(c.throw(stored));
    }
    perform_transform(c, controller, chunk)
}

fn transform_member(c: &mut Context<'_>, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::TransformFulfilled => {
            let [promise] = captured(c)?;
            let value = arg(c, args, 0);
            settle(c, promise, value)?;
            Ok(c.undefined())
        }
        Member::TransformRejected => {
            let [promise, controller] = captured(c)?;
            let failure = arg(c, args, 0);
            let stream = get(c, controller, STREAM)?;
            error(c, stream, failure)?;
            fail(c, promise, failure)?;
            Ok(c.undefined())
        }
        Member::DefaultTransform => {
            let [controller] = captured(c)?;
            let chunk = arg(c, args, 0);
            enqueue(c, controller, chunk)?;
            Ok(c.undefined())
        }
        Member::Construct
        | Member::Readable
        | Member::Writable
        | Member::Inspect
        | Member::ControllerConstruct
        | Member::DesiredSize
        | Member::Enqueue
        | Member::Error
        | Member::Terminate
        | Member::ControllerInspect
        | Member::SinkWrite
        | Member::SinkClose
        | Member::SinkAbort
        | Member::SourcePull
        | Member::SourceCancel
        | Member::BackpressureChanged
        | Member::FinishFulfilled
        | Member::FinishRejected
        | Member::CancelFulfilled
        | Member::CancelRejected => unreachable!("routed to the transform members"),
    }
}

fn finish_member(c: &mut Context<'_>, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::FinishFulfilled => {
            let [stream, promise, reason, close] = captured(c)?;
            finish_fulfilled(c, stream, promise, reason, close)?;
            Ok(c.undefined())
        }
        Member::FinishRejected => {
            let [stream, promise] = captured(c)?;
            let failure = arg(c, args, 0);
            let readable = get(c, stream, READABLE)?;
            let controller = get(c, readable, CONTROLLER)?;
            default_controller_error(c, controller, failure)?;
            fail(c, promise, failure)?;
            Ok(c.undefined())
        }
        Member::CancelFulfilled => {
            let [stream, promise, reason] = captured(c)?;
            cancel_fulfilled(c, stream, promise, reason)?;
            Ok(c.undefined())
        }
        Member::CancelRejected => {
            let [stream, promise] = captured(c)?;
            let failure = arg(c, args, 0);
            let writable = get(c, stream, WRITABLE)?;
            let controller = get(c, writable, CONTROLLER)?;
            error_if_needed(c, controller, failure)?;
            unblock_write(c, stream)?;
            fail(c, promise, failure)?;
            Ok(c.undefined())
        }
        Member::Construct
        | Member::Readable
        | Member::Writable
        | Member::Inspect
        | Member::ControllerConstruct
        | Member::DesiredSize
        | Member::Enqueue
        | Member::Error
        | Member::Terminate
        | Member::ControllerInspect
        | Member::SinkWrite
        | Member::SinkClose
        | Member::SinkAbort
        | Member::SourcePull
        | Member::SourceCancel
        | Member::BackpressureChanged
        | Member::TransformFulfilled
        | Member::TransformRejected
        | Member::DefaultTransform => unreachable!("routed to the finish members"),
    }
}

/// The sink's close or abort finished: the readable side is errored, or closed or errored by
/// the outcome.
fn finish_fulfilled(
    c: &mut Context<'_>,
    stream: RootId,
    promise: RootId,
    reason: RootId,
    close: RootId,
) -> Done {
    let readable = get(c, stream, READABLE)?;
    if readable::state(c, readable)? == readable::State::Errored {
        let stored = get(c, readable, STORED_ERROR)?;
        return fail(c, promise, stored);
    }
    let controller = get(c, readable, CONTROLLER)?;
    if c.truthy_rooted(close)? {
        default_controller_close(c, controller)?;
    } else {
        default_controller_error(c, controller, reason)?;
    }
    settle_undefined(c, promise)
}

/// The source's cancel finished: the writable side is errored, or unblocked and settled.
fn cancel_fulfilled(c: &mut Context<'_>, stream: RootId, promise: RootId, reason: RootId) -> Done {
    let writable = get(c, stream, WRITABLE)?;
    if writable::state(c, writable)? == writable::State::Errored {
        let stored = get(c, writable, STORED_ERROR)?;
        return fail(c, promise, stored);
    }
    let controller = get(c, writable, CONTROLLER)?;
    error_if_needed(c, controller, reason)?;
    unblock_write(c, stream)?;
    settle_undefined(c, promise)
}
