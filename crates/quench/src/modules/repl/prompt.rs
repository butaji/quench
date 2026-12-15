//! The REPL's prompt (the initial prompt, or the continuation prompt while lines are
//! buffered) and the readline `Interface` methods a REPL server answers: `close`,
//! `setupHistory`, `complete`, `clearBufferedCommand` and `setPrompt`.
use super::input::{buffered, set_buffered};
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::{call_method, get, Context};
use quench_runtime::{RootId, RootedError};

/// The prompt while lines are buffered (Node's `...` with its trailing space).
const CONTINUATION_PROMPT: &str = "... ";

/// `displayPrompt()`: the initial prompt, or the continuation prompt while lines are buffered.
pub(crate) fn display_prompt(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let prompt = if buffered(c, this)?.is_empty() {
        get(c, this, INITIAL_PROMPT)?
    } else {
        c.string_rooted(CONTINUATION_PROMPT)
    };
    let interface = interface_constructor(c)?;
    let prototype = get(c, interface, "prototype")?;
    let set_prompt = get(c, prototype, "setPrompt")?;
    c.call_rooted(set_prompt, this, &[prompt])?;
    let preserve = args.first().copied().unwrap_or_else(|| c.undefined());
    call_method(c, this, "prompt", &[preserve])?;
    Ok(c.undefined())
}

pub(crate) fn set_prompt(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let prompt = args.first().copied().unwrap_or_else(|| c.undefined());
    install_members(
        c,
        this,
        &[Member::Data(
            Key::Name(INITIAL_PROMPT),
            DataValue::Capture(0),
        )],
        Attrs::HIDDEN,
        &[prompt],
    )?;
    let interface = interface_constructor(c)?;
    let prototype = get(c, interface, "prototype")?;
    let set_prompt = get(c, prototype, "setPrompt")?;
    c.call_rooted(set_prompt, this, &[prompt])
}

pub(crate) fn clear_buffered_command(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    set_buffered(c, this, "")?;
    Ok(c.undefined())
}

pub(crate) fn close(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let interface = interface_constructor(c)?;
    let prototype = get(c, interface, "prototype")?;
    let close = get(c, prototype, "close")?;
    crate::modules::shared_event_loop::queue_next_tick(c, close, this, &[])?;
    Ok(c.undefined())
}

pub(crate) fn setup_history(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let callback = args
        .iter()
        .copied()
        .rev()
        .find(|value| c.is_callable_rooted(*value).unwrap_or(false));
    if let Some(callback) = callback {
        let null = c.null();
        let undefined = c.undefined();
        crate::modules::shared_event_loop::queue_next_tick(c, callback, undefined, &[null, this])?;
    }
    Ok(c.undefined())
}

pub(crate) fn complete(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let line = args.first().copied().unwrap_or(undefined);
    let callback = args.get(1).copied().unwrap_or(undefined);
    let completions = c.array_rooted(&[])?;
    let result = c.array_rooted(&[completions, line])?;
    let null = c.null();
    if c.is_callable_rooted(callback)? {
        c.call_rooted(callback, undefined, &[null, result])?;
    }
    Ok(undefined)
}
