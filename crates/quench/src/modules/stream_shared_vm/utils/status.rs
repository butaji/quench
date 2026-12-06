//! How far a stream has come: destroyed, ended, finished, errored, closed and disturbed,
//! read from the readable and writable state objects.

use super::*;

/// `w || r` of a stream.
fn primary_state(c: &mut Context<'_>, stream: RootId) -> Outcome {
    let writable = get(c, stream, "_writableState")?;
    if c.truthy_rooted(writable)? {
        Ok(writable)
    } else {
        get(c, stream, "_readableState")
    }
}

pub(crate) fn is_destroyed(c: &mut Context<'_>, stream: RootId) -> Result<Tri, RootedError> {
    if !is_node_stream(c, stream)? {
        return Ok(None);
    }
    let state = primary_state(c, stream)?;
    let key = intrinsic(c, |i| i.slot(Slot::IsDestroyed))?;
    let marked = c.get_property_rooted(stream, key)?;
    let state_destroyed = optional(c, state, "destroyed")?;
    Ok(Some(
        truthy_member(c, stream, "destroyed")?
            || c.truthy_rooted(marked)?
            || c.truthy_rooted(state_destroyed)?,
    ))
}

pub(crate) fn is_writable_ended(c: &mut Context<'_>, stream: RootId) -> Result<Tri, RootedError> {
    if !is_writable_node_stream(c, stream)? {
        return Ok(None);
    }
    let ended = get(c, stream, "writableEnded")?;
    if as_bool(c, ended) == Some(true) {
        return Ok(Some(true));
    }
    let state = get(c, stream, "_writableState")?;
    let errored = optional(c, state, "errored")?;
    if c.truthy_rooted(errored)? {
        return Ok(Some(false));
    }
    let ended = optional(c, state, "ended")?;
    Ok(as_bool(c, ended))
}

pub(crate) fn is_writable_finished(
    c: &mut Context<'_>,
    stream: RootId,
    strict: Option<bool>,
) -> Result<Tri, RootedError> {
    if !is_writable_node_stream(c, stream)? {
        return Ok(None);
    }
    let finished = get(c, stream, "writableFinished")?;
    if as_bool(c, finished) == Some(true) {
        return Ok(Some(true));
    }
    let state = get(c, stream, "_writableState")?;
    let errored = optional(c, state, "errored")?;
    if c.truthy_rooted(errored)? {
        return Ok(Some(false));
    }
    let finished = optional(c, state, "finished")?;
    let Some(finished) = as_bool(c, finished) else {
        return Ok(None);
    };
    if finished {
        return Ok(Some(true));
    }
    let ended = get(c, state, "ended")?;
    let length = get(c, state, "length")?;
    Ok(Some(
        strict == Some(false)
            && as_bool(c, ended) == Some(true)
            && c.rooted_value(length).and_then(|v| v.as_number()) == Some(0.0),
    ))
}

pub(crate) fn is_readable_ended(c: &mut Context<'_>, stream: RootId) -> Result<Tri, RootedError> {
    if !is_readable_node_stream(c, stream, false)? {
        return Ok(None);
    }
    let ended = get(c, stream, "readableEnded")?;
    if as_bool(c, ended) == Some(true) {
        return Ok(Some(true));
    }
    let state = get(c, stream, "_readableState")?;
    if !c.truthy_rooted(state)? || truthy_member(c, state, "errored")? {
        return Ok(Some(false));
    }
    let ended = get(c, state, "ended")?;
    Ok(as_bool(c, ended))
}

pub(crate) fn is_readable_finished(
    c: &mut Context<'_>,
    stream: RootId,
    strict: Option<bool>,
) -> Result<Tri, RootedError> {
    if !is_readable_node_stream(c, stream, false)? {
        return Ok(None);
    }
    let state = get(c, stream, "_readableState")?;
    let errored = optional(c, state, "errored")?;
    if c.truthy_rooted(errored)? {
        return Ok(Some(false));
    }
    let emitted = optional(c, state, "endEmitted")?;
    let Some(emitted) = as_bool(c, emitted) else {
        return Ok(None);
    };
    if emitted {
        return Ok(Some(true));
    }
    let ended = get(c, state, "ended")?;
    let length = get(c, state, "length")?;
    Ok(Some(
        strict == Some(false)
            && as_bool(c, ended) == Some(true)
            && c.rooted_value(length).and_then(|v| v.as_number()) == Some(0.0),
    ))
}

/// `stream[symbol] != null ? stream[symbol]` for an `isReadable`/`isWritable` override.
fn marked(c: &mut Context<'_>, stream: RootId, slot: Slot) -> Result<Option<RootId>, RootedError> {
    if !c.truthy_rooted(stream)? {
        return Ok(None);
    }
    let key = intrinsic(c, |i| i.slot(slot))?;
    let value = c.get_property_rooted(stream, key)?;
    Ok((!is_nullish(c, value)).then_some(value))
}

/// `isReadable(stream)`: `Some` of the override's truthiness when it is no boolean.
pub(crate) fn is_readable(c: &mut Context<'_>, stream: RootId) -> Result<Tri, RootedError> {
    if let Some(value) = marked(c, stream, Slot::IsReadable)? {
        return Ok(Some(c.truthy_rooted(value)?));
    }
    let readable = optional(c, stream, "readable")?;
    if as_bool(c, readable).is_none() {
        return Ok(None);
    }
    if is_destroyed(c, stream)? == Some(true) {
        return Ok(Some(false));
    }
    Ok(Some(
        is_readable_node_stream(c, stream, false)?
            && truthy_member(c, stream, "readable")?
            && is_readable_finished(c, stream, None)? != Some(true),
    ))
}

pub(crate) fn is_writable(c: &mut Context<'_>, stream: RootId) -> Result<Tri, RootedError> {
    if let Some(value) = marked(c, stream, Slot::IsWritable)? {
        return Ok(Some(c.truthy_rooted(value)?));
    }
    let writable = optional(c, stream, "writable")?;
    if as_bool(c, writable).is_none() {
        return Ok(None);
    }
    if is_destroyed(c, stream)? == Some(true) {
        return Ok(Some(false));
    }
    Ok(Some(
        is_writable_node_stream(c, stream)?
            && truthy_member(c, stream, "writable")?
            && is_writable_ended(c, stream)? != Some(true),
    ))
}

/// `isFinished(stream, opts)`; `options` gives `readable`/`writable` `false` to skip a half.
pub(crate) fn is_finished(
    c: &mut Context<'_>,
    stream: RootId,
    options: Option<RootId>,
) -> Result<Tri, RootedError> {
    if !is_node_stream(c, stream)? {
        return Ok(None);
    }
    if is_destroyed(c, stream)? == Some(true) {
        return Ok(Some(true));
    }
    let skips = |c: &mut Context<'_>, name: &str| -> Result<bool, RootedError> {
        match options {
            Some(options) => {
                let value = optional(c, options, name)?;
                Ok(is_false(c, value))
            }
            None => Ok(false),
        }
    };
    if !skips(c, "readable")? && is_readable(c, stream)? == Some(true) {
        return Ok(Some(false));
    }
    if !skips(c, "writable")? && is_writable(c, stream)? == Some(true) {
        return Ok(Some(false));
    }
    Ok(Some(true))
}

/// `isWritableErrored(stream)`: the error (or `null`).
pub(crate) fn writable_errored(c: &mut Context<'_>, stream: RootId) -> Outcome {
    half_errored(c, stream, "writableErrored", "_writableState")
}

pub(crate) fn readable_errored(c: &mut Context<'_>, stream: RootId) -> Outcome {
    half_errored(c, stream, "readableErrored", "_readableState")
}

fn half_errored(c: &mut Context<'_>, stream: RootId, own: &str, state: &str) -> Outcome {
    if !is_node_stream(c, stream)? {
        return Ok(c.null());
    }
    let errored = get(c, stream, own)?;
    if c.truthy_rooted(errored)? {
        return Ok(errored);
    }
    let state = get(c, stream, state)?;
    let errored = optional(c, state, "errored")?;
    if is_nullish(c, errored) {
        Ok(c.null())
    } else {
        Ok(errored)
    }
}

/// `isClosed(stream)`: a boolean, or `null` when the stream does not say.
pub(crate) fn is_closed(c: &mut Context<'_>, stream: RootId) -> Outcome {
    if !is_node_stream(c, stream)? {
        return Ok(c.null());
    }
    let closed = get(c, stream, "closed")?;
    if as_bool(c, closed).is_some() {
        return Ok(closed);
    }
    let writable_state = get(c, stream, "_writableState")?;
    let readable_state = get(c, stream, "_readableState")?;
    let writable_closed = optional(c, writable_state, "closed")?;
    let readable_closed = optional(c, readable_state, "closed")?;
    if as_bool(c, writable_closed).is_some() || as_bool(c, readable_closed).is_some() {
        return Ok(if c.truthy_rooted(writable_closed)? {
            writable_closed
        } else {
            readable_closed
        });
    }
    let own = get(c, stream, "_closed")?;
    if as_bool(c, own).is_some() && is_outgoing_message(c, stream)? {
        return Ok(own);
    }
    Ok(c.null())
}

fn is_boolean_member(c: &mut Context<'_>, object: RootId, name: &str) -> Result<bool, RootedError> {
    let value = get(c, object, name)?;
    Ok(as_bool(c, value).is_some())
}

fn is_outgoing_message(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    for name in [
        "_closed",
        "_defaultKeepAlive",
        "_removedConnection",
        "_removedContLen",
    ] {
        if !is_boolean_member(c, stream, name)? {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) fn is_server_response(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    Ok(is_boolean_member(c, stream, "_sent100")? && is_outgoing_message(c, stream)?)
}

pub(crate) fn is_server_request(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    if !is_boolean_member(c, stream, "_consuming")? || !is_boolean_member(c, stream, "_dumped")? {
        return Ok(false);
    }
    let request = get(c, stream, "req")?;
    let upgrade = optional(c, request, "upgradeOrConnect")?;
    Ok(is_undefined(c, upgrade))
}

/// `isRequest(stream)`: an outgoing client request.
pub(crate) fn is_request(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    if is_nullish(c, stream) || !truthy_member(c, stream, "setHeader")? {
        return Ok(false);
    }
    has_function(c, stream, "abort")
}

pub(crate) fn will_emit_close(c: &mut Context<'_>, stream: RootId) -> Result<Tri, RootedError> {
    if !is_node_stream(c, stream)? {
        return Ok(None);
    }
    let state = primary_state(c, stream)?;
    if !c.truthy_rooted(state)? {
        return Ok(Some(is_server_response(c, stream)?));
    }
    let closed = get(c, state, "closed")?;
    Ok(Some(
        truthy_member(c, state, "autoDestroy")?
            && truthy_member(c, state, "emitClose")?
            && is_false(c, closed),
    ))
}

/// The first of `candidates` that is not nullish, as `a ?? b ?? ...` reads them.
fn first_defined(
    c: &mut Context<'_>,
    stream: RootId,
    candidates: &[(Option<&str>, &str)],
) -> Outcome {
    for &(state, name) in candidates {
        let holder = match state {
            Some(state) => get(c, stream, state)?,
            None => stream,
        };
        let value = optional(c, holder, name)?;
        if !is_nullish(c, value) {
            return Ok(value);
        }
    }
    Ok(c.undefined())
}

pub(crate) fn is_disturbed(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    if !c.truthy_rooted(stream)? {
        return Ok(false);
    }
    let key = intrinsic(c, |i| i.slot(Slot::IsDisturbed))?;
    let marked = c.get_property_rooted(stream, key)?;
    if !is_nullish(c, marked) {
        return c.truthy_rooted(marked);
    }
    Ok(
        truthy_member(c, stream, "readableDidRead")?
            || truthy_member(c, stream, "readableAborted")?,
    )
}

pub(crate) fn is_errored(c: &mut Context<'_>, stream: RootId) -> Result<bool, RootedError> {
    if !c.truthy_rooted(stream)? {
        return Ok(false);
    }
    let key = intrinsic(c, |i| i.slot(Slot::IsErrored))?;
    let marked = c.get_property_rooted(stream, key)?;
    if !is_nullish(c, marked) {
        return c.truthy_rooted(marked);
    }
    let value = first_defined(
        c,
        stream,
        &[
            (None, "readableErrored"),
            (None, "writableErrored"),
            (Some("_readableState"), "errorEmitted"),
            (Some("_writableState"), "errorEmitted"),
            (Some("_readableState"), "errored"),
            (Some("_writableState"), "errored"),
        ],
    )?;
    c.truthy_rooted(value)
}
