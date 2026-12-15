//! Reading a Blob's bytes: `arrayBuffer()` and the stream over its parts.

use super::*;

/// `arrayBuffer()`: the parts are read one per microtask, as the binding's reader delivers
/// them, and joined.
pub(super) fn array_buffer(c: &mut Context<'_>, state: RootId) -> Outcome {
    let promise = deferred(c)?;
    let handle = get(c, state, HANDLE)?;
    let chunks = binding::handle_chunks(c, handle)?;
    let views = chunks
        .into_iter()
        .map(|chunk| c.uint8_array_from_rooted(chunk))
        .collect::<Result<Vec<_>, _>>()?;
    let views = c.array_rooted(&views)?;
    let zero = c.number(0.0);
    let read = record(c, &[CHUNKS, NEXT], &[views, zero])?;
    read_step(c, read, promise)?;
    Ok(promise)
}

pub(super) fn read_step(
    c: &mut Context<'_>,
    read: RootId,
    promise: RootId,
) -> Result<(), RootedError> {
    let views = get(c, read, CHUNKS)?;
    let views = c.array_like_values_rooted(views)?;
    let next = web::num(c, read, NEXT)? as usize;
    if next >= views.len() {
        let mut bytes = Vec::new();
        for view in views {
            bytes.extend(c.view_bytes_rooted(view).unwrap_or_default());
        }
        let joined = c.uint8_array_from_rooted(bytes)?;
        let buffer = get(c, joined, "buffer")?;
        return c.resolve_promise_rooted(promise, buffer);
    }
    web::put_num(c, read, NEXT, (next + 1) as f64)?;
    let task = function(c, Member::ReadStep, "", &[read, promise])?;
    c.queue_microtask_rooted(task, &[])
}

/// `stream()`: a byte stream over the parts, pulled one part per microtask while the
/// stream wants more.
pub(super) fn stream(c: &mut Context<'_>, state: RootId) -> Outcome {
    let handle = get(c, state, HANDLE)?;
    let chunks = binding::handle_chunks(c, handle)?;
    let views = chunks
        .into_iter()
        .map(|chunk| c.uint8_array_from_rooted(chunk))
        .collect::<Result<Vec<_>, _>>()?;
    let views = c.array_rooted(&views)?;
    let zero = c.number(0.0);
    let pending = c.array_rooted(&[])?;
    let read = record(c, &[CHUNKS, NEXT, PENDING], &[views, zero, pending])?;
    let source = c.object_rooted()?;
    let kind = c.string_rooted("bytes");
    put(c, source, "type", kind)?;
    for (name, member) in [
        ("start", Member::StreamStart),
        ("pull", Member::StreamPull),
        ("cancel", Member::StreamCancel),
    ] {
        let method = function(c, member, name, &[read])?;
        put(c, source, name, method)?;
    }
    let strategy = c.object_rooted()?;
    let zero = c.number(0.0);
    put(c, strategy, "highWaterMark", zero)?;
    let classes = web::classes(c)?;
    let readable = get(c, classes, Brand::ReadableStream.name())?;
    c.construct_rooted(readable, readable, &[source, strategy])
}

pub(super) fn pending_pulls(c: &mut Context<'_>, read: RootId) -> Result<Vec<RootId>, RootedError> {
    let pending = get(c, read, PENDING)?;
    c.array_like_values_rooted(pending)
}

pub(super) fn set_pending_pulls(
    c: &mut Context<'_>,
    read: RootId,
    pulls: &[RootId],
) -> Result<(), RootedError> {
    let pending = c.array_rooted(pulls)?;
    put(c, read, PENDING, pending)
}

/// One `reader.pull` of the stream's `readNext`.
pub(super) fn stream_step(c: &mut Context<'_>, read: RootId) -> Result<(), RootedError> {
    let mut pulls = pending_pulls(c, read)?;
    if pulls.is_empty() {
        return Ok(());
    }
    let controller = get(c, read, CONTROLLER)?;
    let views = get(c, read, CHUNKS)?;
    let views = c.array_like_values_rooted(views)?;
    let next = web::num(c, read, NEXT)? as usize;
    let Some(&view) = views.get(next) else {
        call_method(c, controller, "close", &[])?;
        let request = get(c, controller, "byobRequest")?;
        if !is_nullish(c, request) {
            let zero = c.number(0.0);
            call_method(c, request, "respond", &[zero])?;
        }
        let first = pulls.remove(0);
        set_pending_pulls(c, read, &pulls)?;
        return crate::modules::js::settle_undefined(c, first);
    };
    web::put_num(c, read, NEXT, (next + 1) as f64)?;
    if c.view_bytes_rooted(view)
        .is_some_and(|bytes| !bytes.is_empty())
    {
        call_method(c, controller, "enqueue", &[view])?;
    }
    let task = function(c, Member::StreamStep, "", &[read])?;
    c.queue_microtask_rooted(task, &[])
}
