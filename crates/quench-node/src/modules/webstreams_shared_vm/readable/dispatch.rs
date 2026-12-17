//! `ReadableStream`'s host members, routed to the class each one belongs to.

use super::*;
use crate::modules::host_members::{captured, current};

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    match current::<Member>(c)?.route() {
        ReadableRoute::Constructor(member) => constructor_member(c, this, args, member),
        ReadableRoute::Stream(member) => stream_member(c, this, args, member),
        ReadableRoute::Reader(member) => reader_member(c, this, args, member),
        ReadableRoute::Controller(member) => controller_member(c, this, args, member),
        ReadableRoute::Callback(member) => callback_member(c, args, member),
        ReadableRoute::Iterator(member) => iterator_member(c, this, args, member),
        ReadableRoute::Tee(member) => tee_member(c, args, member),
        ReadableRoute::From(member) => from_member(c, args, member),
    }
}

fn constructor_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: ConstructorMember,
) -> Outcome {
    match member {
        ConstructorMember::Construct => {
            crate::modules::util_shared_vm::require_new(c, Brand::ReadableStream.name(), None)?;
            construct(c, this, args)
        }
        ConstructorMember::ReaderConstruct => {
            crate::modules::util_shared_vm::require_new(c, Brand::DefaultReader.name(), None)?;
            let stream = arg(c, args, 0);
            initialize_reader(c, this, Brand::DefaultReader, stream)?;
            Ok(c.undefined())
        }
        ConstructorMember::ControllerConstruct => {
            crate::modules::util_shared_vm::require_new(c, Brand::DefaultController.name(), None)?;
            Err(throw(c, WebError::IllegalConstructor))
        }
    }
}

fn stream_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: StreamMember,
) -> Outcome {
    match member {
        StreamMember::Locked => {
            let stream = stream_of(c, this)?;
            let locked = is_locked(c, stream)?;
            Ok(c.boolean(locked))
        }
        StreamMember::Cancel => stream_cancel(c, this, args),
        StreamMember::GetReader => get_reader(c, this, args),
        StreamMember::PipeThrough => pipe::pipe_through(c, this, args),
        StreamMember::PipeTo => pipe::pipe_to(c, this, args),
        StreamMember::Tee => {
            let stream = stream_of(c, this)?;
            tee_stream(c, stream)
        }
        StreamMember::Values => values(c, this, args),
        StreamMember::Inspect => inspect(c, this, args),
        StreamMember::IsDisturbed => {
            let stream = slots(c, this)?;
            let value = flag(c, stream, DISTURBED)?;
            Ok(c.boolean(value))
        }
        StreamMember::IsErrored | StreamMember::IsReadable => stream_state_is(c, this, member),
    }
}

/// `isErrored` and `isReadable`: whether the stream's state is the one `member` names.
fn stream_state_is(c: &mut Context<'_>, this: RootId, member: StreamMember) -> Outcome {
    let wanted = if member == StreamMember::IsErrored {
        State::Errored
    } else {
        State::Readable
    };
    let stream = slots(c, this)?;
    let value = state(c, stream)? == wanted;
    Ok(c.boolean(value))
}

/// `ReadableStream.prototype.cancel(reason)`: a locked stream rejects.
fn stream_cancel(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let Some(stream) = state_of(c, this, Brand::ReadableStream)? else {
        return rejected_with(c, WebError::InvalidThis(Brand::ReadableStream.name()));
    };
    if is_locked(c, stream)? {
        return rejected_with(c, WebError::InvalidState("ReadableStream is locked"));
    }
    let reason = arg(c, args, 0);
    cancel(c, stream, reason)
}

fn reader_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: ReaderMember,
) -> Outcome {
    match member {
        ReaderMember::ReaderRead => reader_read(c, this),
        ReaderMember::ReaderReleaseLock => reader_release_lock(c, this, Brand::DefaultReader),
        ReaderMember::ReaderClosed => reader_closed(c, this, Brand::DefaultReader),
        ReaderMember::ReaderCancel => {
            let reason = arg(c, args, 0);
            reader_cancel(c, this, Brand::DefaultReader, reason)
        }
        ReaderMember::ReaderInspect => reader_inspect(
            c,
            this,
            Brand::DefaultReader,
            &["stream", "readRequests", "close"],
            args,
        ),
    }
}

fn controller_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: ControllerMember,
) -> Outcome {
    let controller = this_state(c, this, Brand::DefaultController)?;
    match member {
        ControllerMember::ControllerDesiredSize => desired_size_value(c, controller),
        ControllerMember::ControllerClose => {
            ensure_open(c, controller)?;
            default_controller_close(c, controller)?;
            Ok(c.undefined())
        }
        ControllerMember::ControllerEnqueue => {
            ensure_open(c, controller)?;
            let chunk = arg(c, args, 0);
            default_controller_enqueue(c, controller, chunk)?;
            Ok(c.undefined())
        }
        ControllerMember::ControllerError => {
            let failure = arg(c, args, 0);
            default_controller_error(c, controller, failure)?;
            Ok(c.undefined())
        }
        ControllerMember::ControllerInspect => {
            let data = c.object_rooted()?;
            custom_inspect(c, this, Brand::DefaultController.name(), data, args)
        }
    }
}

/// The controller's algorithm reactions: the bound error function, the no-ops, and the start
/// and pull reactions that resume the pulls.
fn callback_member(c: &mut Context<'_>, args: &[RootId], member: CallbackMember) -> Outcome {
    match member {
        CallbackMember::ErrorFunction => {
            let [controller] = captured(c)?;
            let failure = arg(c, args, 0);
            default_controller_error(c, controller, failure)?;
            Ok(c.undefined())
        }
        CallbackMember::Nop | CallbackMember::Ignore => Ok(c.undefined()),
        CallbackMember::StartFulfilled => {
            let [controller] = captured(c)?;
            put_flag(c, controller, STARTED, true)?;
            call_pull_if_needed(c, controller)?;
            Ok(c.undefined())
        }
        CallbackMember::StartRejected | CallbackMember::PullRejected => {
            let [controller] = captured(c)?;
            let failure = arg(c, args, 0);
            default_controller_error(c, controller, failure)?;
            Ok(c.undefined())
        }
        CallbackMember::PullFulfilled => {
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

fn iterator_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: IteratorMember,
) -> Outcome {
    match member {
        IteratorMember::IteratorNext => {
            let [state] = captured(c)?;
            iterator_next_method(c, state)
        }
        IteratorMember::IteratorReturn => {
            let [state] = captured(c)?;
            put_flag(c, state, iteration::STARTED, true)?;
            let value = arg(c, args, 0);
            chain_step(c, state, ChainStep::Return, value)
        }
        IteratorMember::IteratorSelf => Ok(this),
        IteratorMember::IteratorNextSteps => {
            let [state] = captured(c)?;
            next_steps(c, state)
        }
        IteratorMember::IteratorReturnSteps => {
            let [state, value] = captured(c)?;
            return_steps(c, state, value)
        }
        IteratorMember::IteratorReturnFulfilled => {
            let [promise, finished] = captured(c)?;
            settle(c, promise, finished)?;
            Ok(c.undefined())
        }
        IteratorMember::IteratorReturnRejected => {
            let [promise] = captured(c)?;
            let failure = arg(c, args, 0);
            fail(c, promise, failure)?;
            Ok(c.undefined())
        }
    }
}

/// The iterator's `next()`: the first call starts the iteration, then the steps chain.
fn iterator_next_method(c: &mut Context<'_>, state: RootId) -> Outcome {
    if !flag(c, state, iteration::STARTED)? {
        let start = resolved_undefined(c)?;
        put(c, state, iteration::CURRENT, start)?;
        put_flag(c, state, iteration::STARTED, true)?;
    }
    let undefined = c.undefined();
    chain_step(c, state, ChainStep::Next, undefined)
}

fn tee_member(c: &mut Context<'_>, args: &[RootId], member: TeeMember) -> Outcome {
    match member {
        TeeMember::TeePull => {
            let [tee] = captured(c)?;
            tee_pull(c, tee)
        }
        TeeMember::TeeCancel1 | TeeMember::TeeCancel2 => {
            let [tee] = captured(c)?;
            let reason = arg(c, args, 0);
            tee_cancel(c, tee, reason, member == TeeMember::TeeCancel1)
        }
        TeeMember::TeeChunk => {
            let [tee, chunk] = captured(c)?;
            tee_chunk(c, tee, chunk)?;
            Ok(c.undefined())
        }
        TeeMember::TeeClose => {
            let [tee] = captured(c)?;
            tee_close(c, tee)?;
            Ok(c.undefined())
        }
        TeeMember::TeeReaderError => {
            let [tee] = captured(c)?;
            let failure = arg(c, args, 0);
            tee_reader_error(c, tee, failure)?;
            Ok(c.undefined())
        }
    }
}

fn from_member(c: &mut Context<'_>, args: &[RootId], member: FromMember) -> Outcome {
    match member {
        FromMember::From => {
            let iterable = arg(c, args, 0);
            from(c, iterable)
        }
        FromMember::FromPull => {
            let [iterator, stream_cell] = captured(c)?;
            from_pull(c, iterator, stream_cell)
        }
        FromMember::FromPulled => {
            let [stream_cell] = captured(c)?;
            let result = arg(c, args, 0);
            from_pulled(c, stream_cell, result)
        }
        FromMember::FromCancel => {
            let [iterator] = captured(c)?;
            let reason = arg(c, args, 0);
            from_cancel(c, iterator, reason)
        }
        FromMember::FromCanceled => {
            let result = arg(c, args, 0);
            from_canceled(c, result)
        }
        FromMember::FromSyncNext => {
            let [done] = captured(c)?;
            let value = arg(c, args, 0);
            let done = c.truthy_rooted(done)?;
            read_result(c, value, done)
        }
    }
}
