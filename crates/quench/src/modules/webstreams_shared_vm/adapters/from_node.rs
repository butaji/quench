//! Node-to-web conversions: `Readable.toWeb`, `Writable.toWeb` and `Duplex.toWeb`, and the
//! readable/writable pair a Duplex is read and written through.
use super::*;

pub(super) fn member(c: &mut Context<'_>, member: Member, args: &[RootId]) -> Outcome {
    match member {
        Member::ReadableToWeb => {
            let (node, options) = (arg(c, args, 0), arg(c, args, 1));
            readable_from_node(c, node, options)
        }
        Member::WritableToWeb => {
            let node = arg(c, args, 0);
            writable_from_node(c, node)
        }
        Member::ReadableFromWeb
        | Member::WritableFromWeb
        | Member::DuplexToWeb
        | Member::DuplexFromWeb
        | Member::SourceStart
        | Member::SourcePull
        | Member::SourceCancel
        | Member::SourceData
        | Member::SourceFinished
        | Member::SinkStart
        | Member::SinkWrite
        | Member::SinkAbort
        | Member::SinkClose
        | Member::SinkDrain
        | Member::SinkFinished
        | Member::SinkBackpressureFulfilled
        | Member::SinkBackpressureRejected
        | Member::NodeRead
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
        | Member::PumpAbortFailed => {
            let duplex = arg(c, args, 0);
            let (readable, writable) = pair_from_duplex(c, duplex)?;
            literal(c, &["writable", "readable"], &[writable, readable])
        }
    }
}

/// `newReadableStreamFromStreamReadable(streamReadable, options)`.
pub(crate) fn readable_from_node(c: &mut Context<'_>, node: RootId, options: RootId) -> Outcome {
    check_readable_node(c, node)?;
    stream_module(c)?;
    if truthy_tri(utils::is_destroyed(c, node)?) || !truthy_tri(utils::is_readable(c, node)?) {
        return canceled_readable(c);
    }
    let object_mode = get(c, node, "readableObjectMode")?;
    let object_mode = c.truthy_rooted(object_mode)?;
    let high_water_mark = get(c, node, "readableHighWaterMark")?;
    let strategy = readable_strategy(c, options, object_mode, high_water_mark)?;
    let state = record(c, &[NODE], &[node])?;
    put_flag(c, state, OBJECT_MODE, object_mode)?;
    put_flag(c, state, CANCELED, false)?;
    call(c, node, "pause", &[])?;
    let source = readable_source(c, node, state)?;
    construct_web(c, Brand::ReadableStream, &[source, strategy])
}

/// The argument check of `Readable.toWeb`: the node must have a `_readableState`.
fn check_readable_node(c: &mut Context<'_>, node: RootId) -> Done {
    let state_object = if is_nullish(c, node) {
        c.undefined()
    } else {
        get(c, node, "_readableState")?
    };
    if !c.is_object_rooted(state_object)? || is_nullish(c, state_object) {
        let error = crate::modules::util_shared_vm::argument_type_error_with_expected(
            c,
            node,
            "streamReadable",
            "an stream.Readable",
        )?;
        return Err(error);
    }
    Ok(())
}

/// The caller's `strategy`, else a count strategy for object mode and a byte-length one
/// otherwise, both over the node's `highWaterMark`.
fn readable_strategy(
    c: &mut Context<'_>,
    options: RootId,
    object_mode: bool,
    high_water_mark: RootId,
) -> Outcome {
    let given = super::super::optional(c, options, "strategy")?;
    if c.truthy_rooted(given)? {
        return Ok(given);
    }
    let brand = if object_mode {
        Brand::CountStrategy
    } else {
        Brand::ByteLengthStrategy
    };
    high_water_strategy(c, brand, high_water_mark)
}

/// The underlying source of a readable over `node`: its `data` and `finished` callbacks
/// are wired to `state` and the Node stream is paused until the web side pulls.
fn readable_source(c: &mut Context<'_>, node: RootId, state: RootId) -> Outcome {
    let callback = function(c, Member::SourceFinished, "", &[state])?;
    let cleanup = finished(c, node, callback)?;
    put(c, state, CLEANUP, cleanup)?;
    let data = function(c, Member::SourceData, "onData", &[state])?;
    on(c, node, "data", data)?;
    methods(
        c,
        state,
        &[
            ("start", Member::SourceStart),
            ("pull", Member::SourcePull),
            ("cancel", Member::SourceCancel),
        ],
    )
}

/// `newWritableStreamFromStreamWritable(streamWritable)`.
pub(crate) fn writable_from_node(c: &mut Context<'_>, node: RootId) -> Outcome {
    check_writable_node(c, node)?;
    stream_module(c)?;
    if truthy_tri(utils::is_destroyed(c, node)?) || !truthy_tri(utils::is_writable(c, node)?) {
        return closed_writable(c);
    }
    let high_water_mark = get(c, node, "writableHighWaterMark")?;
    let object_mode = get(c, node, "writableObjectMode")?;
    let strategy = writable_strategy(c, object_mode, high_water_mark)?;
    let state = record(c, &[NODE], &[node])?;
    let sink = writable_sink(c, node, state)?;
    construct_web(c, Brand::WritableStream, &[sink, strategy])
}

/// The argument check of `Writable.toWeb`: the node must have `write` and `on` methods.
fn check_writable_node(c: &mut Context<'_>, node: RootId) -> Done {
    let valid = c.truthy_rooted(node)? && {
        let write = get(c, node, "write")?;
        let listen = get(c, node, "on")?;
        c.is_callable_rooted(write)? && c.is_callable_rooted(listen)?
    };
    if !valid {
        let error = crate::modules::util_shared_vm::argument_type_error_with_expected(
            c,
            node,
            "streamWritable",
            "an stream.Writable",
        )?;
        return Err(error);
    }
    Ok(())
}

/// A count strategy for object mode, else the node's `highWaterMark` as given.
fn writable_strategy(c: &mut Context<'_>, object_mode: RootId, high_water_mark: RootId) -> Outcome {
    if c.truthy_rooted(object_mode)? {
        high_water_strategy(c, Brand::CountStrategy, high_water_mark)
    } else {
        literal(c, &["highWaterMark"], &[high_water_mark])
    }
}

/// The underlying sink of a writable over `node`: its `finished` and `drain` callbacks are
/// wired to `state`.
fn writable_sink(c: &mut Context<'_>, node: RootId, state: RootId) -> Outcome {
    let callback = function(c, Member::SinkFinished, "", &[state])?;
    let cleanup = finished(c, node, callback)?;
    put(c, state, CLEANUP, cleanup)?;
    let drain = function(c, Member::SinkDrain, "onDrain", &[state])?;
    on(c, node, "drain", drain)?;
    methods(
        c,
        state,
        &[
            ("start", Member::SinkStart),
            ("write", Member::SinkWrite),
            ("abort", Member::SinkAbort),
            ("close", Member::SinkClose),
        ],
    )
}

/// `newReadableWritablePairFromDuplex(duplex)`: the `(readable, writable)` web streams.
pub(crate) fn pair_from_duplex(
    c: &mut Context<'_>,
    duplex: RootId,
) -> Result<(RootId, RootId), RootedError> {
    check_duplex(c, duplex)?;
    stream_module(c)?;
    if truthy_tri(utils::is_destroyed(c, duplex)?) {
        let writable = closed_writable(c)?;
        let readable = canceled_readable(c)?;
        return Ok((readable, writable));
    }
    let writable = if truthy_tri(utils::is_writable(c, duplex)?) {
        writable_from_node(c, duplex)?
    } else {
        closed_writable(c)?
    };
    let readable = if truthy_tri(utils::is_readable(c, duplex)?) {
        let undefined = c.undefined();
        readable_from_node(c, duplex, undefined)?
    } else {
        canceled_readable(c)?
    };
    Ok((readable, writable))
}

/// The argument check of `Duplex.toWeb`: the duplex must have both stream states.
fn check_duplex(c: &mut Context<'_>, duplex: RootId) -> Done {
    let has_states = !is_nullish(c, duplex) && {
        let writable_state = get(c, duplex, "_writableState")?;
        let readable_state = get(c, duplex, "_readableState")?;
        c.is_object_rooted(writable_state)?
            && !is_nullish(c, writable_state)
            && c.is_object_rooted(readable_state)?
            && !is_nullish(c, readable_state)
    };
    if !has_states {
        let error = crate::modules::util_shared_vm::argument_type_error_with_expected(
            c,
            duplex,
            "duplex",
            "an stream.Duplex",
        )?;
        return Err(error);
    }
    Ok(())
}
