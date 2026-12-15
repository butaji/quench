//! The end of a readable: `endReadable` and its tick, the writable half's end that a
//! duplex follows, and `Symbol.asyncDispose`.

use crate::modules::node_errors_shared_vm::{ABORTED, AbortLayout, Cause, abort_error};
use super::*;

/// `endReadable(stream)`.
pub(super) fn end_readable(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    let state = state_of(c, stream)?;
    if !state::has(c, state, END_EMITTED)? {
        change(c, state, ENDED, 0)?;
        tick(c, Tick::EndReadable, &[state, stream])?;
    }
    Ok(())
}

pub(crate) fn end_readable_tick(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (state, stream) = (arg(c, args, 0), arg(c, args, 1));
    let field = bits(c, state)?;
    if field & (state::ERRORED | state::CLOSE_EMITTED | END_EMITTED) != 0
        || number(c, state, "length")? != 0.0
    {
        return Ok(c.undefined());
    }
    change(c, state, END_EMITTED, 0)?;
    emit(c, stream, "end", &[])?;
    let writable = get(c, stream, "writable")?;
    let half_open = get(c, stream, "allowHalfOpen")?;
    let no = c.boolean(false);
    if c.truthy_rooted(writable)? && c.strict_equal_rooted(half_open, no)? {
        tick(c, Tick::EndWritable, &[stream])?;
    } else if state::has(c, state, state::AUTO_DESTROY)? {
        let writable_state = get(c, stream, "_writableState")?;
        let destroy = if c.truthy_rooted(writable_state)? {
            let auto = get(c, writable_state, "autoDestroy")?;
            let finished = get(c, writable_state, "finished")?;
            let writable = get(c, writable_state, "writable")?;
            c.truthy_rooted(auto)?
                && (c.truthy_rooted(finished)? || c.strict_equal_rooted(writable, no)?)
        } else {
            true
        };
        if destroy {
            call_method(c, stream, "destroy", &[])?;
        }
    }
    Ok(c.undefined())
}

pub(crate) fn end_writable_tick(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let stream = arg(c, args, 0);
    let writable = get(c, stream, "writable")?;
    let ended = get(c, stream, "writableEnded")?;
    let destroyed = get(c, stream, "destroyed")?;
    if c.truthy_rooted(writable)? && !c.truthy_rooted(ended)? && !c.truthy_rooted(destroyed)? {
        call_method(c, stream, "end", &[])?;
    }
    Ok(c.undefined())
}

/// `Readable.prototype[Symbol.asyncDispose]()`.
pub(crate) fn async_dispose(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let destroyed = get(c, this, "destroyed")?;
    let mut error = c.undefined();
    if !c.truthy_rooted(destroyed)? {
        let ended = get(c, this, "readableEnded")?;
        error = if c.truthy_rooted(ended)? {
            c.null()
        } else {
            abort_error(c, ABORTED, AbortLayout::CodeName, None, None)?
        };
        call_method(c, this, "destroy", &[error])?;
    }
    super::super::eos::settle_when_finished(c, this, error, super::super::eos::Tolerated::Same)
}
