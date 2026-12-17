//! `TransformStream`'s host members: the class members, the controller's members, the sink and
//! source algorithms, and the reactions that settle their promises.

use super::*;
use crate::modules::host_members::{captured, current};

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    match current::<Member>(c)?.route() {
        TransformRoute::Class(member) => class_member(c, this, args, member),
        TransformRoute::Controller(member) => controller_member(c, this, args, member),
        TransformRoute::Sink(member) => sink_member(c, args, member),
        TransformRoute::Transform(member) => transform_member(c, args, member),
        TransformRoute::Finish(member) => finish_member(c, args, member),
    }
}

fn class_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: TransformClassMember,
) -> Outcome {
    match member {
        TransformClassMember::Construct => {
            crate::modules::util_shared_vm::require_new(c, Brand::TransformStream.name(), None)?;
            construct(c, this, args)
        }
        TransformClassMember::Readable | TransformClassMember::Writable => {
            let stream = this_state(c, this, Brand::TransformStream)?;
            side(c, stream, member == TransformClassMember::Readable)
        }
        TransformClassMember::Inspect => {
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
        TransformClassMember::ControllerConstruct => {
            crate::modules::util_shared_vm::require_new(
                c,
                Brand::TransformController.name(),
                None,
            )?;
            Err(throw(c, WebError::IllegalConstructor))
        }
    }
}

fn controller_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: ControllerMember,
) -> Outcome {
    let controller = this_state(c, this, Brand::TransformController)?;
    match member {
        ControllerMember::DesiredSize => {
            let stream = get(c, controller, STREAM)?;
            let readable_controller = readable_controller(c, stream)?;
            readable::desired_size_value(c, readable_controller)
        }
        ControllerMember::Enqueue => {
            let chunk = arg(c, args, 0);
            enqueue(c, controller, chunk)?;
            Ok(c.undefined())
        }
        ControllerMember::Error => {
            let stream = get(c, controller, STREAM)?;
            let reason = arg(c, args, 0);
            error(c, stream, reason)?;
            Ok(c.undefined())
        }
        ControllerMember::Terminate => {
            terminate(c, controller)?;
            Ok(c.undefined())
        }
        ControllerMember::ControllerInspect => {
            let stream = get(c, controller, STREAM)?;
            let stream = get(c, stream, SELF)?;
            let data = literal(c, &["stream"], &[stream])?;
            custom_inspect(c, this, Brand::TransformController.name(), data, args)
        }
    }
}

fn sink_member(c: &mut Context<'_>, args: &[RootId], member: SinkMember) -> Outcome {
    match member {
        SinkMember::SinkWrite => {
            let [stream] = captured(c)?;
            let chunk = arg(c, args, 0);
            sink_write(c, stream, chunk)
        }
        SinkMember::SinkClose => {
            let [stream] = captured(c)?;
            let undefined = c.undefined();
            finish(c, stream, Finish::Close, undefined)
        }
        SinkMember::SinkAbort => {
            let [stream] = captured(c)?;
            let reason = arg(c, args, 0);
            sink_abort(c, stream, reason)
        }
        SinkMember::SourcePull => {
            let [stream] = captured(c)?;
            source_pull(c, stream)
        }
        SinkMember::SourceCancel => {
            let [stream] = captured(c)?;
            let reason = arg(c, args, 0);
            source_cancel(c, stream, reason)
        }
        SinkMember::BackpressureChanged => {
            let [stream, controller, chunk] = captured(c)?;
            backpressure_changed(c, stream, controller, chunk)
        }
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

fn transform_member(c: &mut Context<'_>, args: &[RootId], member: TransformMember) -> Outcome {
    match member {
        TransformMember::TransformFulfilled => {
            let [promise] = captured(c)?;
            let value = arg(c, args, 0);
            settle(c, promise, value)?;
            Ok(c.undefined())
        }
        TransformMember::TransformRejected => {
            let [promise, controller] = captured(c)?;
            let failure = arg(c, args, 0);
            let stream = get(c, controller, STREAM)?;
            error(c, stream, failure)?;
            fail(c, promise, failure)?;
            Ok(c.undefined())
        }
        TransformMember::DefaultTransform => {
            let [controller] = captured(c)?;
            let chunk = arg(c, args, 0);
            enqueue(c, controller, chunk)?;
            Ok(c.undefined())
        }
    }
}

fn finish_member(c: &mut Context<'_>, args: &[RootId], member: FinishMember) -> Outcome {
    match member {
        FinishMember::FinishFulfilled => {
            let [stream, promise, reason, close] = captured(c)?;
            finish_fulfilled(c, stream, promise, reason, close)?;
            Ok(c.undefined())
        }
        FinishMember::FinishRejected => {
            let [stream, promise] = captured(c)?;
            let failure = arg(c, args, 0);
            let readable = get(c, stream, READABLE)?;
            let controller = get(c, readable, CONTROLLER)?;
            default_controller_error(c, controller, failure)?;
            fail(c, promise, failure)?;
            Ok(c.undefined())
        }
        FinishMember::CancelFulfilled => {
            let [stream, promise, reason] = captured(c)?;
            cancel_fulfilled(c, stream, promise, reason)?;
            Ok(c.undefined())
        }
        FinishMember::CancelRejected => {
            let [stream, promise] = captured(c)?;
            let failure = arg(c, args, 0);
            let writable = get(c, stream, WRITABLE)?;
            let controller = get(c, writable, CONTROLLER)?;
            error_if_needed(c, controller, failure)?;
            unblock_write(c, stream)?;
            fail(c, promise, failure)?;
            Ok(c.undefined())
        }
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
