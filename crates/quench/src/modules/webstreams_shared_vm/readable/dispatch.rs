//! `ReadableStream`'s host members, routed to the class each one belongs to.

use super::*;
use crate::modules::host_members::{captured, current};

pub(crate) fn member(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let member: Member = current(c)?;
    match member {
        Member::Construct | Member::ReaderConstruct | Member::ControllerConstruct => {
            constructor_member(c, this, args, member)
        }
        Member::Locked
        | Member::Cancel
        | Member::GetReader
        | Member::PipeThrough
        | Member::PipeTo
        | Member::Tee
        | Member::Values
        | Member::Inspect
        | Member::IsDisturbed
        | Member::IsErrored
        | Member::IsReadable => stream_member(c, this, args, member),
        Member::ReaderRead
        | Member::ReaderReleaseLock
        | Member::ReaderClosed
        | Member::ReaderCancel
        | Member::ReaderInspect => reader_member(c, this, args, member),
        Member::ControllerDesiredSize
        | Member::ControllerClose
        | Member::ControllerEnqueue
        | Member::ControllerError
        | Member::ControllerInspect => controller_member(c, this, args, member),
        Member::From
        | Member::ErrorFunction
        | Member::Nop
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::PullFulfilled
        | Member::PullRejected
        | Member::Ignore
        | Member::IteratorNext
        | Member::IteratorReturn
        | Member::IteratorSelf
        | Member::IteratorNextSteps
        | Member::IteratorReturnSteps
        | Member::IteratorReturnFulfilled
        | Member::IteratorReturnRejected
        | Member::TeePull
        | Member::TeeCancel1
        | Member::TeeCancel2
        | Member::TeeChunk
        | Member::TeeClose
        | Member::TeeReaderError
        | Member::FromPull
        | Member::FromPulled
        | Member::FromCancel
        | Member::FromCanceled
        | Member::FromSyncNext => member_rest(c, this, args, member),
    }
}

/// The members of the callbacks, the iterators, the tee and `from`.
fn member_rest(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::ErrorFunction
        | Member::Nop
        | Member::Ignore
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::PullRejected
        | Member::PullFulfilled => callback_member(c, args, member),
        Member::IteratorNext
        | Member::IteratorReturn
        | Member::IteratorSelf
        | Member::IteratorNextSteps
        | Member::IteratorReturnSteps
        | Member::IteratorReturnFulfilled
        | Member::IteratorReturnRejected => iterator_member(c, this, args, member),
        Member::TeePull
        | Member::TeeCancel1
        | Member::TeeCancel2
        | Member::TeeChunk
        | Member::TeeClose
        | Member::TeeReaderError => tee_member(c, args, member),
        Member::From
        | Member::FromPull
        | Member::FromPulled
        | Member::FromCancel
        | Member::FromCanceled
        | Member::FromSyncNext => from_member(c, args, member),
        Member::Construct
        | Member::Locked
        | Member::Cancel
        | Member::GetReader
        | Member::PipeThrough
        | Member::PipeTo
        | Member::Tee
        | Member::Values
        | Member::Inspect
        | Member::IsDisturbed
        | Member::IsErrored
        | Member::IsReadable
        | Member::ReaderConstruct
        | Member::ReaderRead
        | Member::ReaderReleaseLock
        | Member::ReaderClosed
        | Member::ReaderCancel
        | Member::ReaderInspect
        | Member::ControllerConstruct
        | Member::ControllerDesiredSize
        | Member::ControllerClose
        | Member::ControllerEnqueue
        | Member::ControllerError
        | Member::ControllerInspect => unreachable!("routed to the member groups"),
    }
}

fn constructor_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    match member {
        Member::Construct => {
            crate::modules::util_shared_vm::require_new(c, Brand::ReadableStream.name(), None)?;
            construct(c, this, args)
        }
        Member::ReaderConstruct => {
            crate::modules::util_shared_vm::require_new(c, Brand::DefaultReader.name(), None)?;
            let stream = arg(c, args, 0);
            initialize_reader(c, this, Brand::DefaultReader, stream)?;
            Ok(c.undefined())
        }
        Member::ControllerConstruct => {
            crate::modules::util_shared_vm::require_new(c, Brand::DefaultController.name(), None)?;
            Err(throw(c, WebError::IllegalConstructor))
        }
        Member::Locked
        | Member::Cancel
        | Member::GetReader
        | Member::PipeThrough
        | Member::PipeTo
        | Member::Tee
        | Member::Values
        | Member::From
        | Member::Inspect
        | Member::IsDisturbed
        | Member::IsErrored
        | Member::IsReadable
        | Member::ReaderRead
        | Member::ReaderReleaseLock
        | Member::ReaderClosed
        | Member::ReaderCancel
        | Member::ReaderInspect
        | Member::ControllerDesiredSize
        | Member::ControllerClose
        | Member::ControllerEnqueue
        | Member::ControllerError
        | Member::ControllerInspect
        | Member::ErrorFunction
        | Member::Nop
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::PullFulfilled
        | Member::PullRejected
        | Member::Ignore
        | Member::IteratorNext
        | Member::IteratorReturn
        | Member::IteratorSelf
        | Member::IteratorNextSteps
        | Member::IteratorReturnSteps
        | Member::IteratorReturnFulfilled
        | Member::IteratorReturnRejected
        | Member::TeePull
        | Member::TeeCancel1
        | Member::TeeCancel2
        | Member::TeeChunk
        | Member::TeeClose
        | Member::TeeReaderError
        | Member::FromPull
        | Member::FromPulled
        | Member::FromCancel
        | Member::FromCanceled
        | Member::FromSyncNext => unreachable!("routed to the constructors"),
    }
}

fn stream_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::Locked => {
            let stream = stream_of(c, this)?;
            let locked = is_locked(c, stream)?;
            Ok(c.boolean(locked))
        }
        Member::Cancel => stream_cancel(c, this, args),
        Member::GetReader => get_reader(c, this, args),
        Member::PipeThrough => pipe::pipe_through(c, this, args),
        Member::PipeTo => pipe::pipe_to(c, this, args),
        Member::Tee => {
            let stream = stream_of(c, this)?;
            tee_stream(c, stream)
        }
        Member::Values => values(c, this, args),
        Member::Inspect => inspect(c, this, args),
        Member::IsDisturbed | Member::IsErrored | Member::IsReadable => {
            stream_flag(c, this, member)
        }
        Member::Construct
        | Member::From
        | Member::ReaderConstruct
        | Member::ReaderRead
        | Member::ReaderReleaseLock
        | Member::ReaderClosed
        | Member::ReaderCancel
        | Member::ReaderInspect
        | Member::ControllerConstruct
        | Member::ControllerDesiredSize
        | Member::ControllerClose
        | Member::ControllerEnqueue
        | Member::ControllerError
        | Member::ControllerInspect
        | Member::ErrorFunction
        | Member::Nop
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::PullFulfilled
        | Member::PullRejected
        | Member::Ignore
        | Member::IteratorNext
        | Member::IteratorReturn
        | Member::IteratorSelf
        | Member::IteratorNextSteps
        | Member::IteratorReturnSteps
        | Member::IteratorReturnFulfilled
        | Member::IteratorReturnRejected
        | Member::TeePull
        | Member::TeeCancel1
        | Member::TeeCancel2
        | Member::TeeChunk
        | Member::TeeClose
        | Member::TeeReaderError
        | Member::FromPull
        | Member::FromPulled
        | Member::FromCancel
        | Member::FromCanceled
        | Member::FromSyncNext => unreachable!("routed to the stream members"),
    }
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

/// The `disturbed`, `errored` and `readable` brand checks of a stream's internal slots.
fn stream_flag(c: &mut Context<'_>, this: RootId, member: Member) -> Outcome {
    let stream = slots(c, this)?;
    let value = match member {
        Member::IsDisturbed => flag(c, stream, DISTURBED)?,
        Member::IsErrored => state(c, stream)? == State::Errored,
        Member::Construct
        | Member::Locked
        | Member::Cancel
        | Member::GetReader
        | Member::PipeThrough
        | Member::PipeTo
        | Member::Tee
        | Member::Values
        | Member::From
        | Member::Inspect
        | Member::IsReadable
        | Member::ReaderConstruct
        | Member::ReaderRead
        | Member::ReaderReleaseLock
        | Member::ReaderClosed
        | Member::ReaderCancel
        | Member::ReaderInspect
        | Member::ControllerConstruct
        | Member::ControllerDesiredSize
        | Member::ControllerClose
        | Member::ControllerEnqueue
        | Member::ControllerError
        | Member::ControllerInspect
        | Member::ErrorFunction
        | Member::Nop
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::PullFulfilled
        | Member::PullRejected
        | Member::Ignore
        | Member::IteratorNext
        | Member::IteratorReturn
        | Member::IteratorSelf
        | Member::IteratorNextSteps
        | Member::IteratorReturnSteps
        | Member::IteratorReturnFulfilled
        | Member::IteratorReturnRejected
        | Member::TeePull
        | Member::TeeCancel1
        | Member::TeeCancel2
        | Member::TeeChunk
        | Member::TeeClose
        | Member::TeeReaderError
        | Member::FromPull
        | Member::FromPulled
        | Member::FromCancel
        | Member::FromCanceled
        | Member::FromSyncNext => state(c, stream)? == State::Readable,
    };
    Ok(c.boolean(value))
}

fn reader_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::ReaderRead => reader_read(c, this),
        Member::ReaderReleaseLock => reader_release_lock(c, this, Brand::DefaultReader),
        Member::ReaderClosed => reader_closed(c, this, Brand::DefaultReader),
        Member::ReaderCancel => {
            let reason = arg(c, args, 0);
            reader_cancel(c, this, Brand::DefaultReader, reason)
        }
        Member::ReaderInspect => reader_inspect(
            c,
            this,
            Brand::DefaultReader,
            &["stream", "readRequests", "close"],
            args,
        ),
        Member::Construct
        | Member::Locked
        | Member::Cancel
        | Member::GetReader
        | Member::PipeThrough
        | Member::PipeTo
        | Member::Tee
        | Member::Values
        | Member::From
        | Member::Inspect
        | Member::IsDisturbed
        | Member::IsErrored
        | Member::IsReadable
        | Member::ReaderConstruct
        | Member::ControllerConstruct
        | Member::ControllerDesiredSize
        | Member::ControllerClose
        | Member::ControllerEnqueue
        | Member::ControllerError
        | Member::ControllerInspect
        | Member::ErrorFunction
        | Member::Nop
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::PullFulfilled
        | Member::PullRejected
        | Member::Ignore
        | Member::IteratorNext
        | Member::IteratorReturn
        | Member::IteratorSelf
        | Member::IteratorNextSteps
        | Member::IteratorReturnSteps
        | Member::IteratorReturnFulfilled
        | Member::IteratorReturnRejected
        | Member::TeePull
        | Member::TeeCancel1
        | Member::TeeCancel2
        | Member::TeeChunk
        | Member::TeeClose
        | Member::TeeReaderError
        | Member::FromPull
        | Member::FromPulled
        | Member::FromCancel
        | Member::FromCanceled
        | Member::FromSyncNext => unreachable!("routed to the reader members"),
    }
}

fn controller_member(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    member: Member,
) -> Outcome {
    let controller = this_state(c, this, Brand::DefaultController)?;
    match member {
        Member::ControllerDesiredSize => desired_size_value(c, controller),
        Member::ControllerClose => {
            ensure_open(c, controller)?;
            default_controller_close(c, controller)?;
            Ok(c.undefined())
        }
        Member::ControllerEnqueue => {
            ensure_open(c, controller)?;
            let chunk = arg(c, args, 0);
            default_controller_enqueue(c, controller, chunk)?;
            Ok(c.undefined())
        }
        Member::ControllerError => {
            let failure = arg(c, args, 0);
            default_controller_error(c, controller, failure)?;
            Ok(c.undefined())
        }
        Member::ControllerInspect => {
            let data = c.object_rooted()?;
            custom_inspect(c, this, Brand::DefaultController.name(), data, args)
        }
        Member::Construct
        | Member::Locked
        | Member::Cancel
        | Member::GetReader
        | Member::PipeThrough
        | Member::PipeTo
        | Member::Tee
        | Member::Values
        | Member::From
        | Member::Inspect
        | Member::IsDisturbed
        | Member::IsErrored
        | Member::IsReadable
        | Member::ReaderConstruct
        | Member::ReaderRead
        | Member::ReaderReleaseLock
        | Member::ReaderClosed
        | Member::ReaderCancel
        | Member::ReaderInspect
        | Member::ControllerConstruct
        | Member::ErrorFunction
        | Member::Nop
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::PullFulfilled
        | Member::PullRejected
        | Member::Ignore
        | Member::IteratorNext
        | Member::IteratorReturn
        | Member::IteratorSelf
        | Member::IteratorNextSteps
        | Member::IteratorReturnSteps
        | Member::IteratorReturnFulfilled
        | Member::IteratorReturnRejected
        | Member::TeePull
        | Member::TeeCancel1
        | Member::TeeCancel2
        | Member::TeeChunk
        | Member::TeeClose
        | Member::TeeReaderError
        | Member::FromPull
        | Member::FromPulled
        | Member::FromCancel
        | Member::FromCanceled
        | Member::FromSyncNext => unreachable!("routed to the controller members"),
    }
}

/// The controller's algorithm reactions: the bound error function, the no-ops, and the start
/// and pull reactions that resume the pulls.
fn callback_member(c: &mut Context<'_>, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::ErrorFunction => {
            let [controller] = captured(c)?;
            let failure = arg(c, args, 0);
            default_controller_error(c, controller, failure)?;
            Ok(c.undefined())
        }
        Member::Nop | Member::Ignore => Ok(c.undefined()),
        Member::StartFulfilled => {
            let [controller] = captured(c)?;
            put_flag(c, controller, STARTED, true)?;
            call_pull_if_needed(c, controller)?;
            Ok(c.undefined())
        }
        Member::StartRejected | Member::PullRejected => {
            let [controller] = captured(c)?;
            let failure = arg(c, args, 0);
            default_controller_error(c, controller, failure)?;
            Ok(c.undefined())
        }
        Member::PullFulfilled => {
            let [controller] = captured(c)?;
            put_flag(c, controller, PULLING, false)?;
            if flag(c, controller, PULL_AGAIN)? {
                put_flag(c, controller, PULL_AGAIN, false)?;
                call_pull_if_needed(c, controller)?;
            }
            Ok(c.undefined())
        }
        Member::Construct
        | Member::Locked
        | Member::Cancel
        | Member::GetReader
        | Member::PipeThrough
        | Member::PipeTo
        | Member::Tee
        | Member::Values
        | Member::From
        | Member::Inspect
        | Member::IsDisturbed
        | Member::IsErrored
        | Member::IsReadable
        | Member::ReaderConstruct
        | Member::ReaderRead
        | Member::ReaderReleaseLock
        | Member::ReaderClosed
        | Member::ReaderCancel
        | Member::ReaderInspect
        | Member::ControllerConstruct
        | Member::ControllerDesiredSize
        | Member::ControllerClose
        | Member::ControllerEnqueue
        | Member::ControllerError
        | Member::ControllerInspect
        | Member::IteratorNext
        | Member::IteratorReturn
        | Member::IteratorSelf
        | Member::IteratorNextSteps
        | Member::IteratorReturnSteps
        | Member::IteratorReturnFulfilled
        | Member::IteratorReturnRejected
        | Member::TeePull
        | Member::TeeCancel1
        | Member::TeeCancel2
        | Member::TeeChunk
        | Member::TeeClose
        | Member::TeeReaderError
        | Member::FromPull
        | Member::FromPulled
        | Member::FromCancel
        | Member::FromCanceled
        | Member::FromSyncNext => unreachable!("routed to the controller callbacks"),
    }
}

fn iterator_member(c: &mut Context<'_>, this: RootId, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::IteratorNext => {
            let [state] = captured(c)?;
            iterator_next_method(c, state)
        }
        Member::IteratorReturn => {
            let [state] = captured(c)?;
            put_flag(c, state, iteration::STARTED, true)?;
            let value = arg(c, args, 0);
            chain_step(c, state, Member::IteratorReturnSteps, value)
        }
        Member::IteratorSelf => Ok(this),
        Member::IteratorNextSteps => {
            let [state] = captured(c)?;
            next_steps(c, state)
        }
        Member::IteratorReturnSteps => {
            let [state, value] = captured(c)?;
            return_steps(c, state, value)
        }
        Member::IteratorReturnFulfilled => {
            let [promise, finished] = captured(c)?;
            settle(c, promise, finished)?;
            Ok(c.undefined())
        }
        Member::IteratorReturnRejected => {
            let [promise] = captured(c)?;
            let failure = arg(c, args, 0);
            fail(c, promise, failure)?;
            Ok(c.undefined())
        }
        Member::Construct
        | Member::Locked
        | Member::Cancel
        | Member::GetReader
        | Member::PipeThrough
        | Member::PipeTo
        | Member::Tee
        | Member::Values
        | Member::From
        | Member::Inspect
        | Member::IsDisturbed
        | Member::IsErrored
        | Member::IsReadable
        | Member::ReaderConstruct
        | Member::ReaderRead
        | Member::ReaderReleaseLock
        | Member::ReaderClosed
        | Member::ReaderCancel
        | Member::ReaderInspect
        | Member::ControllerConstruct
        | Member::ControllerDesiredSize
        | Member::ControllerClose
        | Member::ControllerEnqueue
        | Member::ControllerError
        | Member::ControllerInspect
        | Member::ErrorFunction
        | Member::Nop
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::PullFulfilled
        | Member::PullRejected
        | Member::Ignore
        | Member::TeePull
        | Member::TeeCancel1
        | Member::TeeCancel2
        | Member::TeeChunk
        | Member::TeeClose
        | Member::TeeReaderError
        | Member::FromPull
        | Member::FromPulled
        | Member::FromCancel
        | Member::FromCanceled
        | Member::FromSyncNext => unreachable!("routed to the iterator members"),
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
    chain_step(c, state, Member::IteratorNextSteps, undefined)
}

fn tee_member(c: &mut Context<'_>, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::TeePull => {
            let [tee] = captured(c)?;
            tee_pull(c, tee)
        }
        Member::TeeCancel1 | Member::TeeCancel2 => {
            let [tee] = captured(c)?;
            let reason = arg(c, args, 0);
            tee_cancel(c, tee, reason, member == Member::TeeCancel1)
        }
        Member::TeeChunk => {
            let [tee, chunk] = captured(c)?;
            tee_chunk(c, tee, chunk)?;
            Ok(c.undefined())
        }
        Member::TeeClose => {
            let [tee] = captured(c)?;
            tee_close(c, tee)?;
            Ok(c.undefined())
        }
        Member::TeeReaderError => {
            let [tee] = captured(c)?;
            let failure = arg(c, args, 0);
            tee_reader_error(c, tee, failure)?;
            Ok(c.undefined())
        }
        Member::Construct
        | Member::Locked
        | Member::Cancel
        | Member::GetReader
        | Member::PipeThrough
        | Member::PipeTo
        | Member::Tee
        | Member::Values
        | Member::From
        | Member::Inspect
        | Member::IsDisturbed
        | Member::IsErrored
        | Member::IsReadable
        | Member::ReaderConstruct
        | Member::ReaderRead
        | Member::ReaderReleaseLock
        | Member::ReaderClosed
        | Member::ReaderCancel
        | Member::ReaderInspect
        | Member::ControllerConstruct
        | Member::ControllerDesiredSize
        | Member::ControllerClose
        | Member::ControllerEnqueue
        | Member::ControllerError
        | Member::ControllerInspect
        | Member::ErrorFunction
        | Member::Nop
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::PullFulfilled
        | Member::PullRejected
        | Member::Ignore
        | Member::IteratorNext
        | Member::IteratorReturn
        | Member::IteratorSelf
        | Member::IteratorNextSteps
        | Member::IteratorReturnSteps
        | Member::IteratorReturnFulfilled
        | Member::IteratorReturnRejected
        | Member::FromPull
        | Member::FromPulled
        | Member::FromCancel
        | Member::FromCanceled
        | Member::FromSyncNext => unreachable!("routed to the tee members"),
    }
}

fn from_member(c: &mut Context<'_>, args: &[RootId], member: Member) -> Outcome {
    match member {
        Member::From => {
            let iterable = arg(c, args, 0);
            from(c, iterable)
        }
        Member::FromPull => {
            let [iterator, stream_cell] = captured(c)?;
            from_pull(c, iterator, stream_cell)
        }
        Member::FromPulled => {
            let [stream_cell] = captured(c)?;
            let result = arg(c, args, 0);
            from_pulled(c, stream_cell, result)
        }
        Member::FromCancel => {
            let [iterator] = captured(c)?;
            let reason = arg(c, args, 0);
            from_cancel(c, iterator, reason)
        }
        Member::FromCanceled => {
            let result = arg(c, args, 0);
            from_canceled(c, result)
        }
        Member::FromSyncNext => {
            let [done] = captured(c)?;
            let value = arg(c, args, 0);
            let done = c.truthy_rooted(done)?;
            read_result(c, value, done)
        }
        Member::Construct
        | Member::Locked
        | Member::Cancel
        | Member::GetReader
        | Member::PipeThrough
        | Member::PipeTo
        | Member::Tee
        | Member::Values
        | Member::Inspect
        | Member::IsDisturbed
        | Member::IsErrored
        | Member::IsReadable
        | Member::ReaderConstruct
        | Member::ReaderRead
        | Member::ReaderReleaseLock
        | Member::ReaderClosed
        | Member::ReaderCancel
        | Member::ReaderInspect
        | Member::ControllerConstruct
        | Member::ControllerDesiredSize
        | Member::ControllerClose
        | Member::ControllerEnqueue
        | Member::ControllerError
        | Member::ControllerInspect
        | Member::ErrorFunction
        | Member::Nop
        | Member::StartFulfilled
        | Member::StartRejected
        | Member::PullFulfilled
        | Member::PullRejected
        | Member::Ignore
        | Member::IteratorNext
        | Member::IteratorReturn
        | Member::IteratorSelf
        | Member::IteratorNextSteps
        | Member::IteratorReturnSteps
        | Member::IteratorReturnFulfilled
        | Member::IteratorReturnRejected
        | Member::TeePull
        | Member::TeeCancel1
        | Member::TeeCancel2
        | Member::TeeChunk
        | Member::TeeClose
        | Member::TeeReaderError => unreachable!("routed to the from members"),
    }
}
