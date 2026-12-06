//! Listener bookkeeping: a `data` or `readable` listener switches a stream's flowing and
//! readable-listening modes, and removing one switches them back.

use super::*;

fn event_is(c: &mut Context<'_>, event: RootId, name: &str) -> Result<bool, RootedError> {
    Ok(is_string(c, event) && c.string_text(event)?.is_some_and(|text| text == name))
}

/// `Stream.prototype[method]`, the EventEmitter member a readable override extends.
fn emitter_member(c: &mut Context<'_>, method: &str) -> Outcome {
    let stream = intrinsic(c, |i| i.class(Class::Stream))?;
    let prototype = get(c, stream, "prototype")?;
    get(c, prototype, method)
}

pub(crate) fn on_listener(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (event, listener) = (arg(c, args, 0), arg(c, args, 1));
    let add = emitter_member(c, "on")?;
    let result = c.call_rooted(add, this, &[event, listener])?;
    let state = state_of(c, this)?;
    if event_is(c, event, "data")? {
        change(c, state, DATA_LISTENING, 0)?;
        if listener_count(c, this, "readable")? > 0.0 {
            change(c, state, READABLE_LISTENING, 0)?;
        }
        if bits(c, state)? & (HAS_FLOWING | FLOWING) != HAS_FLOWING {
            call_method(c, this, "resume", &[])?;
        }
    } else if event_is(c, event, "readable")?
        && bits(c, state)? & (END_EMITTED | READABLE_LISTENING) == 0
    {
        let field = change(
            c,
            state,
            READABLE_LISTENING | NEED_READABLE | HAS_FLOWING,
            FLOWING | EMITTED_READABLE,
        )?;
        if number(c, state, "length")? != 0.0 {
            emit_readable(c, this)?;
        } else if field & READING == 0 {
            tick(c, Tick::ReadZero, &[this])?;
        }
    }
    Ok(result)
}

pub(crate) fn remove_listener_method(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Outcome {
    let (event, listener) = (arg(c, args, 0), arg(c, args, 1));
    let state = state_of(c, this)?;
    let remove = emitter_member(c, "removeListener")?;
    let result = c.call_rooted(remove, this, &[event, listener])?;
    if event_is(c, event, "readable")? {
        tick(c, Tick::UpdateReadableListening, &[this])?;
    } else if event_is(c, event, "data")? && listener_count(c, this, "data")? == 0.0 {
        change(c, state, 0, DATA_LISTENING)?;
    }
    Ok(result)
}

pub(crate) fn remove_all_listeners(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let remove = emitter_member(c, "removeAllListeners")?;
    let result = c.call_rooted(remove, this, args)?;
    let event = arg(c, args, 0);
    if is_undefined(c, event) || event_is(c, event, "readable")? {
        tick(c, Tick::UpdateReadableListening, &[this])?;
    }
    Ok(result)
}

pub(crate) fn update_readable_listening_tick(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Outcome {
    let stream = arg(c, args, 0);
    let state = state_of(c, stream)?;
    if listener_count(c, stream, "readable")? > 0.0 {
        change(c, state, READABLE_LISTENING, 0)?;
    } else {
        change(c, state, 0, READABLE_LISTENING)?;
    }
    let field = bits(c, state)?;
    if field & (HAS_PAUSED | PAUSED | RESUME_SCHEDULED) == HAS_PAUSED | RESUME_SCHEDULED {
        change(c, state, HAS_FLOWING | FLOWING, 0)?;
    } else if field & DATA_LISTENING != 0 {
        call_method(c, stream, "resume", &[])?;
    } else if field & READABLE_LISTENING == 0 {
        change(c, state, 0, HAS_FLOWING | FLOWING)?;
    }
    Ok(c.undefined())
}

pub(crate) fn read_zero_tick(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let stream = arg(c, args, 0);
    let zero = c.number(0.0);
    call_method(c, stream, "read", &[zero])?;
    Ok(c.undefined())
}
