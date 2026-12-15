//! `node:domain` emitters: `EventEmitter.init` adopts an emitter into the active domain, and
//! `emit` runs an emitter's events inside its domain.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::members::run_in;
use super::*;

/// The domain-aware `EventEmitter.init`: an emitter made in a domain (other than a domain)
/// belongs to it.
pub(crate) fn emitter_init(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = state(c)?;
    let null = c.null();
    install_members(
        c,
        this,
        &[
            Member::Data(Key::Name(DOMAIN), DataValue::Capture(0)),
        ],
        Attrs::HIDDEN,
        &[null],
    )?;
    let exports = get(c, state, STATE_EXPORTS)?;
    let active = get(c, exports, ACTIVE)?;
    if c.truthy_rooted(active)? && !is_domain(c, state, this)? {
        put(c, this, DOMAIN, active)?;
    }
    let init = get(c, state, STATE_INIT)?;
    c.call_rooted(init, this, args)
}

/// Whether `emit` bypasses the domain: an `'error'` with listeners of its own, an emitter with
/// no domain, or the `process` itself.
fn bypasses_domain(
    c: &mut Context<'_>,
    this: RootId,
    domain: RootId,
    process: RootId,
    kind: RootId,
    is_error: bool,
) -> Result<bool, RootedError> {
    let listened = is_error && {
        let count = call_method(c, this, "listenerCount", &[kind])?;
        c.to_number(count)? > 0.0
    };
    Ok(listened || nullish(c, domain) || c.strict_equal_rooted(this, process)?)
}

/// The error an `'error'` event with no listener carries: its first argument when truthy, else
/// a new `Unhandled error.` (decorated with its code).
fn unhandled_error_object(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let error = c.error_rooted("Unhandled error.")?;
    crate::modules::node_errors_shared_vm::decorate_error(
        c,
        error,
        crate::modules::codes::UNHANDLED_ERROR,
    )?;
    Ok(error)
}

/// The error an unhandled `'error'` event dispatches: an object error names the emitter and is
/// marked as thrown by it for `domain`.
fn emitter_error(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    domain: RootId,
) -> Result<RootId, RootedError> {
    let provided = arg(c, args, 1);
    let error = if args.len() > 1 && c.truthy_rooted(provided)? {
        provided
    } else {
        unhandled_error_object(c)?
    };
    if c.is_object_rooted(error)? {
        put(c, error, "domainEmitter", this)?;
        mark_error(c, error, domain, false)?;
    }
    Ok(error)
}

/// The number of entries of `original` kept when every top entry equal to `active` is unwound.
fn unwound_depth(
    c: &mut Context<'_>,
    original: &[RootId],
    active: RootId,
) -> Result<usize, RootedError> {
    let mut kept = original.len();
    while kept > 0 && c.strict_equal_rooted(active, original[kept - 1])? {
        kept -= 1;
    }
    Ok(kept)
}

/// Keeps `kept` entries of the domain stack, making the entry beneath the top the active domain.
fn unwind_to(
    c: &mut Context<'_>,
    state: RootId,
    original: &[RootId],
    kept: usize,
) -> Result<(), RootedError> {
    truncate_stack(c, state, kept)?;
    let parent = match kept.checked_sub(1) {
        Some(top) => original[top],
        None => c.null(),
    };
    set_active(c, state, parent)?;
    update_capture(c, state)
}

/// Puts the domain stack back as `original`, with `active` as the active domain.
fn restore_stack(
    c: &mut Context<'_>,
    state: RootId,
    original: &[RootId],
    active: RootId,
) -> Result<(), RootedError> {
    let restored = c.array_rooted(original)?;
    install_members(
        c,
        state,
        &[
            Member::Data(Key::Name(STATE_STACK), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[restored],
    )?;
    let exports = get(c, state, STATE_EXPORTS)?;
    install_members(
        c,
        exports,
        &[
            Member::Data(Key::Name("_stack"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[restored],
    )?;
    set_active(c, state, active)?;
    update_capture(c, state)
}

/// An `'error'` with no listener: the domain's listeners run with the stack unwound past the
/// emitter's own domains, and the stack is then restored.
fn emit_error_outside_domain(
    c: &mut Context<'_>,
    state: RootId,
    process: RootId,
    domain: RootId,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let error = emitter_error(c, this, args, domain)?;
    let original = stack(c, state)?;
    let active = get(c, process, DOMAIN)?;
    let kept = unwound_depth(c, &original, active)?;
    unwind_to(c, state, &original, kept)?;
    let event = c.string_rooted(ERROR_EVENT);
    call_method(c, domain, "emit", &[event, error])?;
    restore_stack(c, state, &original, active)?;
    Ok(c.boolean(false))
}

/// The domain-aware `EventEmitter.prototype.emit`: an emitter's events run inside its
/// domain, and an `'error'` without listeners goes to the domain's, run outside it.
pub(crate) fn emitter_emit(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = state(c)?;
    let emit = get(c, state, STATE_EMIT)?;
    let domain = get(c, this, DOMAIN)?;
    let kind = arg(c, args, 0);
    let is_error = c.string_text(kind)?.as_deref() == Some(ERROR_EVENT);
    let process = process(c)?;
    if bypasses_domain(c, this, domain, process, kind, is_error)? {
        return c.call_rooted(emit, this, args);
    }
    if is_error {
        return emit_error_outside_domain(c, state, process, domain, this, args);
    }
    run_in(c, domain, emit, this, args)
}
