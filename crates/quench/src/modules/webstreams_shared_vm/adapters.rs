//! Adapters between Node streams and web streams (`lib/internal/webstreams/adapters.js`):
//! `Readable.toWeb`/`fromWeb`, `Writable.toWeb`/`fromWeb`, `Duplex.toWeb`/`fromWeb` and the
//! readable/writable pair a compression stream wraps around a zlib stream.

use super::readable::field::{CLOSED, CONTROLLER, PROMISE};
use super::readable::{self, new_request, ReadSteps};
use super::writable::{self, field::READY};
use super::{
    arg, deferred, fail, flag, get, is_nullish, is_undefined, literal, put, put_flag, record,
    resolved_undefined, settle_undefined, slots, state_of, then, throw, Brand, Context, Done,
    Outcome, WebError,
};
use crate::modules::event_target_shared_vm::{
    install_members, Attrs, DataValue, Key, Member as TableMember,
};
use crate::modules::host_members::{captured, current, function, members};
use crate::modules::stream_shared_vm::{destroy::destroyer, utils};
use quench_runtime::{RootId, RootedError};

#[path = "adapters/from_node.rs"]
mod from_node;
#[path = "adapters/node_side.rs"]
mod node_side;
#[path = "adapters/pipeline.rs"]
mod pipeline;
#[path = "adapters/sink.rs"]
mod sink;
#[path = "adapters/source.rs"]
mod source;
#[path = "adapters/steps.rs"]
mod steps;
#[path = "adapters/to_node.rs"]
mod to_node;

pub(crate) use from_node::pair_from_duplex;
pub(crate) use pipeline::pump_to_web;

members!(
    Member,
    "webAdapters",
    [
        ReadableToWeb,
        ReadableFromWeb,
        WritableToWeb,
        WritableFromWeb,
        DuplexToWeb,
        DuplexFromWeb,
        // newReadableStreamFromStreamReadable
        SourceStart,
        SourcePull,
        SourceCancel,
        SourceData,
        SourceFinished,
        // newWritableStreamFromStreamWritable
        SinkStart,
        SinkWrite,
        SinkAbort,
        SinkClose,
        SinkDrain,
        SinkFinished,
        SinkBackpressureFulfilled,
        SinkBackpressureRejected,
        // newStreamReadableFromReadableStream and the readable side of a duplex
        NodeRead,
        NodeReadResult,
        NodeReadFailed,
        NodeReaderClosed,
        NodeReaderFailed,
        // newStreamWritableFromWritableStream and the writable side of a duplex
        NodeWrite,
        NodeWritev,
        NodeFinal,
        NodeWriteReady,
        NodeWritevReady,
        NodeWriteDone,
        NodeWritevDone,
        NodeWriterClosed,
        NodeWriterFailed,
        NodeDestroy,
        NodeDestroyDone,
        NodeDestroyLater,
        NodeThrowLater,
        Ignore,
        // pipeline's pumpToWeb
        PumpResult,
        PumpSyncValue,
        PumpReady,
        PumpDrained,
        PumpClosed,
        PumpFailed,
        PumpAborted,
        PumpAbortFailed,
    ]
);

/// The adapters' closure state.
mod field {
    pub(super) const NODE: &str = "node";
    pub(super) const OBJECT_MODE: &str = "objectMode";
    pub(super) const CANCELED: &str = "wasCanceled";
    pub(super) const CLEANUP: &str = "cleanup";
    pub(super) const BACKPRESSURE: &str = "backpressurePromise";
    pub(super) const CLOSE: &str = "closed";
    pub(crate) use crate::modules::keys::READER;
    pub(crate) use crate::modules::keys::WRITER;
    pub(super) const READABLE_CLOSED: &str = "readableClosed";
    pub(super) const WRITABLE_CLOSED: &str = "writableClosed";
    pub(super) const DECODE_STRINGS: &str = "decodeStrings";
    pub(super) const CALLBACK: &str = "callback";
    pub(crate) use crate::modules::keys::ERROR;
}
use field::*;

/// The `code`s of zlib failures (`ZLIB_FAILURES`): the negative zlib and brotli results and
/// `Z_NEED_DICT`.
/// Declared parameter count of `toWeb(stream, options)` and `fromWeb(stream, options)`.
const OPTIONS_ADAPTER_LENGTH: u32 = 2;
const ZLIB_FAILURES: [&str; 6] = [
    "Z_NEED_DICT",
    "Z_ERRNO",
    "Z_STREAM_ERROR",
    "Z_DATA_ERROR",
    "Z_MEM_ERROR",
    "Z_BUF_ERROR",
];
const ZLIB_VERSION_ERROR: &str = "Z_VERSION_ERROR";
const BROTLI_ERROR_PREFIX: &str = "BROTLI_DECODER_ERROR_";

fn stream_module(c: &mut Context<'_>) -> Outcome {
    crate::host::shared_vm::commonjs::stream_module(c)
}

fn class(c: &mut Context<'_>, name: &str) -> Outcome {
    let stream = stream_module(c)?;
    get(c, stream, name)
}

fn call(c: &mut Context<'_>, object: RootId, method: &str, args: &[RootId]) -> Outcome {
    let function = get(c, object, method)?;
    c.call_rooted(function, object, args)
}

fn truthy_tri(value: utils::Tri) -> bool {
    value == Some(true)
}

/// `handleKnownInternalErrors(cause)`.
fn known_internal_error(c: &mut Context<'_>, cause: RootId) -> Outcome {
    if is_nullish(c, cause) || !c.is_object_rooted(cause)? {
        return Ok(cause);
    }
    let code = get(c, cause, "code")?;
    let Some(code) = c.string_text(code)? else {
        return Ok(cause);
    };
    if code == crate::modules::codes::STREAM_PREMATURE_CLOSE.as_str() {
        return crate::modules::stream_shared_vm::errors::abort_error(c, Some(cause));
    }
    if ZLIB_FAILURES.contains(&code.as_str())
        || code == ZLIB_VERSION_ERROR
        || code.starts_with(BROTLI_ERROR_PREFIX)
    {
        let global = c.global_root()?;
        let type_error = get(c, global, "TypeError")?;
        let options = literal(c, &["cause"], &[cause])?;
        let undefined = c.undefined();
        let error = c.construct_rooted(type_error, type_error, &[undefined, options])?;
        let code = c.string_rooted(&code);
        put(c, error, "code", code)?;
        return Ok(error);
    }
    Ok(cause)
}

fn on(c: &mut Context<'_>, emitter: RootId, event: &str, listener: RootId) -> Done {
    let event = c.string_rooted(event);
    call(c, emitter, "on", &[event, listener]).map(drop)
}

fn finished(c: &mut Context<'_>, stream: RootId, callback: RootId) -> Outcome {
    let module = stream_module(c)?;
    let finished = get(c, module, "finished")?;
    let undefined = c.undefined();
    c.call_rooted(finished, undefined, &[stream, callback])
}

fn construct_web(c: &mut Context<'_>, brand: Brand, args: &[RootId]) -> Outcome {
    let classes = super::classes(c)?;
    let class = get(c, classes, brand.name())?;
    c.construct_rooted(class, class, args)
}

fn closed_writable(c: &mut Context<'_>) -> Outcome {
    let writable = construct_web(c, Brand::WritableStream, &[])?;
    let stream = slots(c, writable)?;
    writable::close(c, stream)?;
    Ok(writable)
}

fn canceled_readable(c: &mut Context<'_>) -> Outcome {
    let readable = construct_web(c, Brand::ReadableStream, &[])?;
    let stream = slots(c, readable)?;
    let undefined = c.undefined();
    readable::cancel(c, stream, undefined)?;
    Ok(readable)
}

fn methods(c: &mut Context<'_>, state: RootId, members: &[(&str, Member)]) -> Outcome {
    let object = c.object_rooted()?;
    for &(name, member) in members {
        let method = function(c, member, name, &[state])?;
        put(c, object, name, method)?;
    }
    Ok(object)
}

fn high_water_strategy(c: &mut Context<'_>, brand: Brand, high_water_mark: RootId) -> Outcome {
    let init = literal(c, &["highWaterMark"], &[high_water_mark])?;
    construct_web(c, brand, &[init])
}

/// Routes a `webAdapters` member to the module of its domain.
pub(crate) fn member(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let member: Member = current(c)?;
    match member {
        Member::ReadableToWeb | Member::WritableToWeb | Member::DuplexToWeb => {
            from_node::member(c, member, args)
        }
        Member::ReadableFromWeb | Member::WritableFromWeb | Member::DuplexFromWeb => {
            to_node::member(c, member, args)
        }
        Member::SourceStart
        | Member::SinkStart
        | Member::SourcePull
        | Member::SourceCancel
        | Member::SourceData
        | Member::SourceFinished => source::member(c, member, args),
        Member::SinkWrite
        | Member::SinkBackpressureFulfilled
        | Member::SinkBackpressureRejected
        | Member::SinkAbort
        | Member::SinkClose
        | Member::SinkDrain
        | Member::SinkFinished => sink::member(c, member, args),
        Member::NodeRead
        | Member::NodeReadResult
        | Member::NodeReadFailed
        | Member::NodeReaderClosed
        | Member::NodeReaderFailed
        | Member::NodeWrite
        | Member::NodeWritev
        | Member::NodeFinal
        | Member::NodeWriteReady
        | Member::NodeWritevReady
        | Member::NodeWriteDone
        | Member::NodeWritevDone
        | Member::NodeWriterClosed
        | Member::NodeWriterFailed
        | Member::NodeDestroy
        | Member::NodeDestroyDone
        | Member::NodeDestroyLater
        | Member::NodeThrowLater
        | Member::Ignore
        | Member::PumpResult
        | Member::PumpSyncValue
        | Member::PumpReady
        | Member::PumpDrained
        | Member::PumpClosed
        | Member::PumpFailed
        | Member::PumpAborted
        | Member::PumpAbortFailed => node_side::member(c, member, args),
    }
}

/// Installs `toWeb` and `fromWeb` on the stream classes.
pub(crate) fn install(
    c: &mut Context<'_>,
    readable: RootId,
    writable: RootId,
    duplex: RootId,
) -> Done {
    for (class, to_web, from_web) in [
        (readable, Member::ReadableToWeb, Member::ReadableFromWeb),
        (writable, Member::WritableToWeb, Member::WritableFromWeb),
        (duplex, Member::DuplexToWeb, Member::DuplexFromWeb),
    ] {
        for (name, member, length) in [
            ("toWeb", to_web, OPTIONS_ADAPTER_LENGTH),
            ("fromWeb", from_web, OPTIONS_ADAPTER_LENGTH),
        ] {
            let length = if member == Member::WritableToWeb || member == Member::DuplexToWeb {
                1
            } else {
                length
            };
            let method = function(c, member, name, &[])?;
            super::set_length(c, method, length)?;
            let key = c.string_rooted(name);
            install_members(
                c,
                class,
                &[TableMember::Data(Key::Rooted(key), DataValue::Capture(0))],
                Attrs::ENUMERABLE,
                &[method],
            )?;
        }
    }
    Ok(())
}
