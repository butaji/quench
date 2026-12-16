//! The `Event` and `CustomEvent` instances: their slot and flags, and the `Event.prototype`
//! and `CustomEvent.prototype` members that read and write them.
use super::class::{custom_inspect, Shallow};

/// The argument position of `initEvent`'s `cancelable`.
const INIT_CANCELABLE_ARG: usize = 2;
use super::*;

/// What an `Event.prototype` getter reads (its function data).
#[derive(Clone, Copy)]
#[repr(u8)]
pub(super) enum EventView {
    Type,
    Bubbles,
    Cancelable,
    Composed,
    DefaultPrevented,
    TimeStamp,
    Target,
    CurrentTarget,
    EventPhase,
    ReturnValue,
    CancelBubble,
}

impl EventView {
    const ALL: [EventView; 11] = [
        EventView::Type,
        EventView::Bubbles,
        EventView::Cancelable,
        EventView::Composed,
        EventView::DefaultPrevented,
        EventView::TimeStamp,
        EventView::Target,
        EventView::CurrentTarget,
        EventView::EventPhase,
        EventView::ReturnValue,
        EventView::CancelBubble,
    ];

    /// The state field the getter reads as stored; `None` when its value is derived.
    fn stored_field(self, dispatching: bool) -> Option<&'static str> {
        match self {
            EventView::Type => Some(field::TYPE),
            EventView::Bubbles => Some(field::BUBBLES),
            EventView::Cancelable => Some(field::CANCELABLE),
            EventView::Composed => Some(field::COMPOSED),
            EventView::DefaultPrevented => Some(field::PREVENTED),
            EventView::TimeStamp => Some(field::TIME_STAMP),
            EventView::Target => Some(field::TARGET),
            EventView::CurrentTarget => dispatching.then_some(field::TARGET),
            EventView::CancelBubble => Some(field::PROPAGATION_STOPPED),
            EventView::EventPhase | EventView::ReturnValue => None,
        }
    }
}

fn event_slot(c: &mut Context<'_>, receiver: RootId) -> Result<RootId, RootedError> {
    receiver_slot(c, receiver, EVENT_SLOT, "Event")
}

/// Validates `new Event(type, options)`'s options: absent, null or any object.
fn event_options(c: &mut Context<'_>, options: RootId) -> Result<(), RootedError> {
    if is_nullish(c, options) || is_object_like(c, options)? {
        return Ok(());
    }
    Err(crate::modules::util_shared_vm::argument_type_error(
        c, options, "options", "Object",
    )?)
}

/// A fresh event slot for `type` with the options' flags.
fn new_event_slot(
    c: &mut Context<'_>,
    kind: RootId,
    options: RootId,
    trusted: bool,
) -> Result<RootId, RootedError> {
    let state = c.null_object_rooted()?;
    put(c, state, field::TYPE, kind)?;
    for name in [field::BUBBLES, field::CANCELABLE, field::COMPOSED] {
        let value = !is_nullish(c, options) && flag(c, options, name)?;
        put_flag(c, state, name, value)?;
    }
    for name in [
        field::PREVENTED,
        field::DISPATCHING,
        field::PROPAGATION_STOPPED,
        field::STOPPED,
        field::PASSIVE,
    ] {
        put_flag(c, state, name, false)?;
    }
    put_flag(c, state, field::TRUSTED, trusted)?;
    let undefined = c.undefined();
    let now = crate::modules::perf_hooks::now(c, undefined, &[])?;
    put(c, state, field::TIME_STAMP, now)?;
    let null = c.null();
    put(c, state, field::TARGET, null)?;
    Ok(state)
}

/// `new Event(type, options)`.
pub(crate) fn event_constructor(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::require_new(c, "Event", None)?;
    if args.is_empty() {
        return Err(missing_args(c, &["type"]));
    }
    let options = arg(c, args, 1);
    event_options(c, options)?;
    let kind = to_dom_string(c, args[0])?;
    let state = new_event_slot(c, kind, options, false)?;
    attach_slot(c, receiver, EVENT_SLOT, state)?;
    Ok(c.undefined())
}

/// A trusted event of `type` made by the host (the `abort` event of an AbortSignal).
pub(in crate::modules) fn trusted_event(
    c: &mut Context<'_>,
    kind: &str,
) -> Result<RootId, RootedError> {
    let data = api(c)?;
    let constructor = get(c, data, "eventCtor")?;
    let prototype = get(c, constructor, "prototype")?;
    let event = c.object_rooted()?;
    c.set_prototype_rooted(event, prototype)?;
    let kind = c.string_rooted(kind);
    let undefined = c.undefined();
    let state = new_event_slot(c, kind, undefined, true)?;
    attach_slot(c, event, EVENT_SLOT, state)?;
    Ok(event)
}

/// The `Event.prototype` getters.
pub(crate) fn event_get(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = event_slot(c, receiver)?;
    let view = c.host_function_data()?;
    let view = EventView::ALL[c.to_number(view)? as usize];
    let dispatching = flag(c, state, field::DISPATCHING)?;
    match view.stored_field(dispatching) {
        Some(name) => get(c, state, name),
        None => derived_view(c, state, view, dispatching),
    }
}

/// The value of a getter the event's state does not hold: the phase, `returnValue`, and
/// `currentTarget` outside a dispatch (null).
fn derived_view(
    c: &mut Context<'_>,
    state: RootId,
    view: EventView,
    dispatching: bool,
) -> Result<RootId, RootedError> {
    Ok(match view {
        EventView::EventPhase => c.number(if dispatching {
            PHASE_AT_TARGET
        } else {
            PHASE_NONE
        }),
        EventView::ReturnValue => {
            let prevented = flag(c, state, field::PREVENTED)?;
            c.boolean(!prevented)
        }
        EventView::Type
        | EventView::Bubbles
        | EventView::Cancelable
        | EventView::Composed
        | EventView::DefaultPrevented
        | EventView::TimeStamp
        | EventView::Target
        | EventView::CurrentTarget
        | EventView::CancelBubble => c.null(),
    })
}

/// `Event.prototype.isTrusted`.
pub(crate) fn event_is_trusted(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    match slot(c, receiver, EVENT_SLOT)? {
        Some(state) => get(c, state, field::TRUSTED),
        None => Ok(c.boolean(false)),
    }
}

fn prevent_default(c: &mut Context<'_>, state: RootId) -> Result<(), RootedError> {
    if flag(c, state, field::CANCELABLE)? && !flag(c, state, field::PASSIVE)? {
        put_flag(c, state, field::PREVENTED, true)?;
    }
    Ok(())
}

/// `set returnValue(value)`: a falsy value prevents the default.
pub(crate) fn event_set_return_value(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = event_slot(c, receiver)?;
    let value = arg(c, args, 0);
    if !c.truthy_rooted(value)? {
        prevent_default(c, state)?;
    }
    Ok(c.undefined())
}

/// `set cancelBubble(value)`: a truthy value stops propagation.
pub(crate) fn event_set_cancel_bubble(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = event_slot(c, receiver)?;
    let value = arg(c, args, 0);
    if c.truthy_rooted(value)? {
        put_flag(c, state, field::PROPAGATION_STOPPED, true)?;
    }
    Ok(c.undefined())
}

pub(crate) fn event_prevent_default(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = event_slot(c, receiver)?;
    prevent_default(c, state)?;
    Ok(c.undefined())
}

pub(crate) fn event_stop_propagation(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = event_slot(c, receiver)?;
    put_flag(c, state, field::PROPAGATION_STOPPED, true)?;
    Ok(c.undefined())
}

pub(crate) fn event_stop_immediate_propagation(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = event_slot(c, receiver)?;
    put_flag(c, state, field::PROPAGATION_STOPPED, true)?;
    put_flag(c, state, field::STOPPED, true)?;
    Ok(c.undefined())
}

/// `composedPath()`: the current target while dispatching.
pub(crate) fn event_composed_path(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = event_slot(c, receiver)?;
    if flag(c, state, field::DISPATCHING)? {
        let target = get(c, state, field::TARGET)?;
        c.array_rooted(&[target])
    } else {
        c.array_rooted(&[])
    }
}

/// `initEvent(type, bubbles = false, cancelable = false)`, ignored while dispatching.
pub(crate) fn event_init_event(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = event_slot(c, receiver)?;
    if args.is_empty() {
        return Err(missing_args(c, &["type"]));
    }
    if flag(c, state, field::DISPATCHING)? {
        return Ok(c.undefined());
    }
    let kind = to_dom_string(c, args[0])?;
    put(c, state, field::TYPE, kind)?;
    for (index, name) in [
        (1, field::BUBBLES),
        (INIT_CANCELABLE_ARG, field::CANCELABLE),
    ] {
        let value = arg(c, args, index);
        let value = c.truthy_rooted(value)?;
        put_flag(c, state, name, value)?;
    }
    Ok(c.undefined())
}

/// `[util.inspect.custom]`: `Event { type, defaultPrevented, cancelable, timeStamp }`.
pub(crate) fn event_inspect(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = event_slot(c, receiver)?;
    let body = c.object_rooted()?;
    for name in [
        field::TYPE,
        field::PREVENTED,
        field::CANCELABLE,
        field::TIME_STAMP,
    ] {
        let value = get(c, state, name)?;
        put(c, body, name, value)?;
    }
    custom_inspect(c, receiver, body, args, Shallow::Name)
}

/// `new CustomEvent(type, options)`: an event carrying `options.detail ?? null`.
pub(crate) fn custom_event_constructor(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::require_new(c, "CustomEvent", None)?;
    if args.is_empty() {
        return Err(missing_args(c, &["type"]));
    }
    event_constructor(c, receiver, args)?;
    let options = arg(c, args, 1);
    let detail = if is_nullish(c, options) {
        c.undefined()
    } else {
        get(c, options, "detail")?
    };
    let detail = if is_nullish(c, detail) {
        c.null()
    } else {
        detail
    };
    attach_slot(c, receiver, DETAIL_SLOT, detail)?;
    Ok(c.undefined())
}

pub(crate) fn custom_event_detail(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    receiver_slot(c, receiver, DETAIL_SLOT, "CustomEvent")
}
