//! `ReadableStream`, its default reader and default controller, the read requests readers
//! queue, `tee` for default streams, `ReadableStream.from` and async iteration
//! (`lib/internal/webstreams/readablestream.js`).

use super::{
    algorithm, arg, attach, attempt, byte, callback, classes, create_error, custom_inspect,
    deferred, dictionary, done_result, expose_closed_promise, fail, flag, get, high_water_mark,
    install_symbol_getter, instance, intrinsic, is_nullish, is_undefined, key, list, literal,
    mark_handled, method_function, num, optional, pipe, present, put, put_flag, put_num,
    read_result, record, rejected, rejected_with, released_error, resolved, resolved_undefined,
    run_algorithm, set_error_function, set_length, settle, settle_undefined, size_algorithm, slots,
    state_of, this_state, throw, upon, Brand, ClassMember, Context, Dictionary, Done, Outcome,
    WebError,
};
use crate::modules::host_members::{function, members};
use quench_runtime::{RootId, RootedError};

members!(
    Member,
    "webReadable",
    ReadableRoute,
    {
        Constructor(ConstructorMember) [Construct, ReaderConstruct, ControllerConstruct],
        Stream(StreamMember) [
            Locked,
            Cancel,
            GetReader,
            PipeThrough,
            PipeTo,
            Tee,
            Values,
            Inspect,
            IsDisturbed,
            IsErrored,
            IsReadable,
        ],
        Reader(ReaderMember) [
            ReaderRead,
            ReaderReleaseLock,
            ReaderClosed,
            ReaderCancel,
            ReaderInspect,
        ],
        Controller(ControllerMember) [
            ControllerDesiredSize,
            ControllerClose,
            ControllerEnqueue,
            ControllerError,
            ControllerInspect,
        ],
        Callback(CallbackMember) [
            /// The stream's `[kControllerErrorFunction]`: its controller's `error`, bound.
            ErrorFunction,
            /// The no-op `[kControllerErrorFunction]` a constructed stream starts with.
            Nop,
            StartFulfilled,
            StartRejected,
            PullFulfilled,
            PullRejected,
            /// A cancel's result, fulfilled with `undefined`.
            Ignore,
        ],
        Iterator(IteratorMember) [
            IteratorNext,
            IteratorReturn,
            IteratorSelf,
            IteratorNextSteps,
            IteratorReturnSteps,
            IteratorReturnFulfilled,
            IteratorReturnRejected,
        ],
        Tee(TeeMember) [TeePull, TeeCancel1, TeeCancel2, TeeChunk, TeeClose, TeeReaderError],
        From(FromMember) [From, FromPull, FromPulled, FromCancel, FromCanceled, FromSyncNext],
    }
);

pub(crate) use super::states::ReadableState as State;

/// The record fields of streams, readers, controllers and read requests.
pub(crate) mod field {
    pub(crate) const SELF: &str = "self";
    pub(crate) use crate::modules::keys::STATE;
    pub(crate) const DISTURBED: &str = "disturbed";
    pub(crate) use crate::modules::keys::READER;
    pub(crate) const STORED_ERROR: &str = "storedError";
    pub(crate) use crate::modules::keys::CONTROLLER;
    pub(crate) const CLOSED_PROMISE: &str = "closedPromise";
    pub(crate) use crate::modules::keys::STREAM;
    pub(crate) const CLOSED: &str = "closed";
    pub(crate) const REQUESTS: &str = "requests";
    pub(crate) const QUEUE: &str = "queue";
    pub(crate) const QUEUE_SIZE: &str = "queueTotalSize";
    pub(crate) const HIGH_WATER_MARK: &str = "highWaterMark";
    pub(crate) use crate::modules::keys::STARTED;
    pub(crate) const CLOSE_REQUESTED: &str = "closeRequested";
    pub(crate) const PULLING: &str = "pulling";
    pub(crate) const PULL_AGAIN: &str = "pullAgain";
    pub(crate) const PULL: &str = "pull";
    pub(crate) use crate::modules::keys::CANCEL;
    pub(crate) use crate::modules::keys::KIND;
    pub(crate) use crate::modules::keys::PROMISE;
    pub(crate) use crate::modules::keys::SIZE;
    pub(crate) use crate::modules::keys::VALUE;
}
use field::*;

#[path = "readable/async_iteration.rs"]
mod async_iteration;
#[path = "readable/constructors.rs"]
mod constructors;
#[path = "readable/controller.rs"]
mod controller;
#[path = "readable/dispatch.rs"]
mod dispatch;
#[path = "readable/from_iterable.rs"]
mod from_iterable;
#[path = "readable/read_request.rs"]
mod read_request;
#[path = "readable/reader.rs"]
mod reader;
#[path = "readable/stream.rs"]
mod stream;
#[path = "readable/tee_steps.rs"]
mod tee_steps;

use async_iteration::*;
pub(crate) use constructors::*;
pub(crate) use controller::*;
pub(crate) use dispatch::member;
pub(crate) use from_iterable::*;
pub(crate) use read_request::*;
pub(crate) use reader::*;
pub(crate) use stream::*;
pub(crate) use tee_steps::*;

/// The fields of a read request beyond its kind.
pub(crate) mod request {
    pub(crate) use crate::modules::keys::READER;
    pub(crate) const ITERATION: &str = "iteration";
    pub(crate) use crate::modules::keys::WRITER;
    pub(crate) const PIPE: &str = "pipe";
    pub(crate) const TEE: &str = "tee";
    pub(crate) const BRANCH: &str = "branch";
    pub(crate) const CHUNK: &str = "chunk";
    pub(crate) use crate::modules::keys::CLOSE;
    pub(crate) use crate::modules::keys::ERROR;
}

/// An async iterator's state: Node's `{ done, current }` and whether a step ran yet.
mod iteration {
    pub(crate) use crate::modules::keys::DONE;
    pub(super) const CURRENT: &str = "current";
    pub(crate) use crate::modules::keys::PREVENT_CANCEL;
    pub(crate) use crate::modules::keys::READER;
    pub(crate) use crate::modules::keys::STARTED;
}

/// A default tee's shared state (`readableStreamDefaultTee`'s variables).
pub(crate) mod tee {
    pub(crate) use crate::modules::keys::READER;
    pub(crate) use crate::modules::keys::STREAM;
    pub(crate) const READING: &str = "reading";
    pub(crate) const CANCELED1: &str = "canceled1";
    pub(crate) const CANCELED2: &str = "canceled2";
    pub(crate) const REASON1: &str = "reason1";
    pub(crate) const REASON2: &str = "reason2";
    pub(crate) const BRANCH1: &str = "branch1";
    pub(crate) const BRANCH2: &str = "branch2";
    pub(crate) const CANCEL_PROMISE: &str = "cancelPromise";
    /// Whether `cancelPromise` was resolved (a deferred's resolve runs once).
    pub(crate) const CANCEL_RESOLVED: &str = "cancelResolved";
    pub(crate) const READ_AGAIN1: &str = "readAgainForBranch1";
    pub(crate) const READ_AGAIN2: &str = "readAgainForBranch2";
}

/// `ReadableStreamDefaultTee` yields two branches.
const TEE_BRANCHES: usize = 2;

fn default_tee(c: &mut Context<'_>, stream: RootId) -> Outcome {
    let reader = default_reader(c, stream)?;
    let reader = slots(c, reader)?;
    let cancel_promise = deferred(c)?;
    let tee = record(
        c,
        &[tee::STREAM, tee::READER, tee::CANCEL_PROMISE],
        &[stream, reader, cancel_promise],
    )?;
    for name in [
        tee::READING,
        tee::CANCELED1,
        tee::CANCELED2,
        tee::CANCEL_RESOLVED,
    ] {
        put_flag(c, tee, name, false)?;
    }
    let undefined = c.undefined();
    let mut branches = [undefined; TEE_BRANCHES];
    for (index, (name, cancel)) in [
        (tee::BRANCH1, Member::TeeCancel1),
        (tee::BRANCH2, Member::TeeCancel2),
    ]
    .into_iter()
    .enumerate()
    {
        let pull = function(c, Member::TeePull, "", &[tee])?;
        let cancel = function(c, cancel, "", &[tee])?;
        let branch = create_readable(c, undefined, pull, cancel, 1.0, undefined)?;
        put(c, tee, name, branch)?;
        branches[index] = get(c, branch, SELF)?;
    }
    let closed = get(c, reader, CLOSED)?;
    upon(c, closed, None, Some(Member::TeeReaderError), &[tee])?;
    c.array_rooted(&branches)
}
