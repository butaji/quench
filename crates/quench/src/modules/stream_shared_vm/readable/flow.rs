//! Flowing and paused modes: `resume`, `pause`, `isPaused`, and the `flow` loop that reads
//! while a stream flows.

use super::*;

pub(crate) fn is_paused(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let state = state_of(c, this)?;
    let field = bits(c, state)?;
    Ok(c.boolean(field & PAUSED != 0 || field & (HAS_FLOWING | FLOWING) == HAS_FLOWING))
}

pub(crate) fn resume(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let state = state_of(c, this)?;
    let field = bits(c, state)?;
    if field & FLOWING == 0 {
        if field & READABLE_LISTENING == 0 {
            change(c, state, HAS_FLOWING | FLOWING, 0)?;
        } else {
            change(c, state, HAS_FLOWING, FLOWING)?;
        }
        if !state::has(c, state, RESUME_SCHEDULED)? {
            change(c, state, RESUME_SCHEDULED, 0)?;
            tick(c, Tick::Resume, &[this, state])?;
        }
    }
    change(c, state, HAS_PAUSED, PAUSED)?;
    Ok(this)
}

pub(crate) fn resume_tick(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (stream, state) = (arg(c, args, 0), arg(c, args, 1));
    let zero = c.number(0.0);
    if !state::has(c, state, READING)? {
        call_method(c, stream, "read", &[zero])?;
    }
    change(c, state, 0, RESUME_SCHEDULED)?;
    emit(c, stream, "resume", &[])?;
    flow(c, stream)?;
    if bits(c, state)? & (FLOWING | READING) == FLOWING {
        call_method(c, stream, "read", &[zero])?;
    }
    Ok(c.undefined())
}

pub(crate) fn pause(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let state = state_of(c, this)?;
    if bits(c, state)? & (HAS_FLOWING | FLOWING) != HAS_FLOWING {
        change(c, state, HAS_FLOWING, FLOWING)?;
        emit(c, this, "pause", &[])?;
    }
    change(c, state, HAS_PAUSED | PAUSED, 0)?;
    Ok(this)
}

/// `flow(stream)`: read while flowing.
pub(super) fn flow(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    let state = state_of(c, stream)?;
    loop {
        let mark = c.root_scope_mark();
        if !state::has(c, state, FLOWING)? {
            break;
        }
        let chunk = call_method(c, stream, "read", &[])?;
        let ended = is_null(c, chunk);
        c.release_roots_since(mark, &[]);
        if ended {
            break;
        }
    }
    Ok(())
}
