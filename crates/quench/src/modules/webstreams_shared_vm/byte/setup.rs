//! Byte-stream controller setup: `setupReadableByteStreamController` and its source form.

use super::*;

/// `setupReadableByteStreamController`: `start` produces the start algorithm's result.
pub(super) fn setup(
    c: &mut Context<'_>,
    stream: RootId,
    algorithms: &[(&str, RootId)],
    internal: bool,
    high_water_mark: f64,
    auto_allocate: RootId,
    start: impl FnOnce(&mut Context<'_>, RootId) -> Outcome,
) -> Outcome {
    let controller = new_controller(
        c,
        stream,
        algorithms,
        internal,
        high_water_mark,
        auto_allocate,
    )?;
    let object = instance(c, Brand::ByteController, controller)?;
    put(c, controller, SELF, object)?;
    put(c, stream, CONTROLLER, controller)?;
    let started = start(c, object)?;
    let promise = deferred(c)?;
    c.resolve_promise_rooted(promise, started)?;
    upon(
        c,
        promise,
        Some(Member::StartFulfilled),
        Some(Member::StartRejected),
        &[controller],
    )?;
    Ok(controller)
}

/// The byte controller's record, with its queues, flags and algorithms, before it starts.
fn new_controller(
    c: &mut Context<'_>,
    stream: RootId,
    algorithms: &[(&str, RootId)],
    internal: bool,
    high_water_mark: f64,
    auto_allocate: RootId,
) -> Outcome {
    let queue = list::new(c)?;
    let pending = list::new(c)?;
    let null = c.null();
    let controller = record(
        c,
        &[STREAM, QUEUE, PENDING, BYOB_REQUEST, AUTO_ALLOCATE],
        &[stream, queue, pending, null, auto_allocate],
    )?;
    for &(name, value) in algorithms {
        put(c, controller, name, value)?;
    }
    put_flag(c, controller, BYTE, true)?;
    put_flag(c, controller, algorithm::INTERNAL, internal)?;
    for name in [CLOSE_REQUESTED, PULL_AGAIN, PULLING, STARTED] {
        put_flag(c, controller, name, false)?;
    }
    put_num(c, controller, QUEUE_SIZE, 0.0)?;
    put_num(c, controller, HIGH_WATER_MARK, high_water_mark)?;
    Ok(controller)
}

/// `setupReadableByteStreamControllerFromSource(stream, source, highWaterMark)`.
pub(crate) fn setup_from_source(
    c: &mut Context<'_>,
    stream: RootId,
    source: RootId,
    high_water_mark: f64,
) -> Done {
    let start = optional(c, source, "start")?;
    let (pull, cancel_algorithm) = source_callbacks(c, source)?;
    let auto_allocate = optional(c, source, AUTO_ALLOCATE)?;
    check_auto_allocate(c, auto_allocate)?;
    let algorithms = [
        (PULL, pull),
        (CANCEL, cancel_algorithm),
        (algorithm::SOURCE, source),
    ];
    setup(
        c,
        stream,
        &algorithms,
        false,
        high_water_mark,
        auto_allocate,
        |c, controller| {
            if c.truthy_rooted(start)? {
                c.call_rooted(start, source, &[controller])
            } else {
                Ok(c.undefined())
            }
        },
    )?;
    Ok(())
}

/// The `pull` and `cancel` algorithms of a source; `undefined` for a nullish source.
fn source_callbacks(c: &mut Context<'_>, source: RootId) -> Result<(RootId, RootId), RootedError> {
    if super::super::is_nullish(c, source) {
        return Ok((c.undefined(), c.undefined()));
    }
    let pull = callback(c, source, PULL, "source.pull")?;
    let cancel_algorithm = callback(c, source, CANCEL, "source.cancel")?;
    Ok((pull, cancel_algorithm))
}

/// `autoAllocateChunkSize` of a source is never zero.
fn check_auto_allocate(c: &mut Context<'_>, auto_allocate: RootId) -> Done {
    if c.rooted_value(auto_allocate)
        .and_then(|value| value.as_number())
        == Some(0.0)
    {
        return Err(throw(
            c,
            WebError::ArgValue("source.autoAllocateChunkSize", auto_allocate),
        ));
    }
    Ok(())
}

/// `createReadableByteStream(start, pull, cancel)` over internal algorithms, started.
pub(crate) fn create_byte_readable(
    c: &mut Context<'_>,
    pull: RootId,
    cancel_algorithm: RootId,
) -> Outcome {
    let undefined = c.undefined();
    let stream = readable::create_readable_shell(c)?;
    setup(
        c,
        stream,
        &[(PULL, pull), (CANCEL, cancel_algorithm)],
        true,
        0.0,
        undefined,
        |_, _| Ok(undefined),
    )?;
    Ok(stream)
}
