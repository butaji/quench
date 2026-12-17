//! The `Event`, `CustomEvent` and `EventTarget` constructors and their members, installed on
//! the API object by `install`.

use super::super::event::EventView;
use super::*;

/// Builds the classes and defines `Event`, `CustomEvent` and `EventTarget` on `api`.
pub(crate) fn install(c: &mut Context<'_>, data: RootId) -> Result<(), RootedError> {
    let (event, prototype, length) = install_event(c, data)?;
    install_custom_event(c, data, event, prototype, length)?;
    install_event_target(c, data)
}

/// `Event` with its constants, members, `isTrusted` and tag. Returns the constructor, its
/// prototype and the `length` value the other classes share.
fn install_event(
    c: &mut Context<'_>,
    data: RootId,
) -> Result<(RootId, RootId, RootId), RootedError> {
    let event = c.host_constructor_named(
        crate::host::shared_vm::operation!("eventConstructor"),
        "Event",
    )?;
    let length = c.number(1.0);
    install_members(
        c,
        event,
        &[Member::Data(Key::Name("length"), DataValue::Capture(0))],
        Attrs::CONFIGURABLE,
        &[length],
    )?;
    let phases =
        PHASES.map(|(name, phase)| Member::Data(Key::Name(name), DataValue::Number(phase)));
    install_members(c, event, &phases, Attrs::of(&[Attr::Enumerable]), &[])?;
    let prototype = get(c, event, "prototype")?;
    install_members(c, prototype, &EVENT_MEMBERS, Attrs::ENUMERABLE, &[])?;
    install_is_trusted(c, prototype)?;
    install_tag_and_inspect(
        c,
        prototype,
        "Event",
        Some(crate::host::shared_vm::marked_operation!("eventInspect")),
    )?;
    put(c, data, "eventCtor", event)?;
    Ok((event, prototype, length))
}

/// `Event.prototype.isTrusted`: a read-only accessor.
fn install_is_trusted(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let trusted = c.host_function_named(
        crate::host::shared_vm::operation!("eventIsTrusted"),
        "isTrusted",
    )?;
    install_members(
        c,
        prototype,
        &[Member::AccessorValues {
            key: Key::Name("isTrusted"),
            get: Some(0),
            set: None,
        }],
        Attrs::of(&[Attr::Enumerable]),
        &[trusted],
    )
}

/// `CustomEvent`, inheriting from `Event` and carrying `detail`.
fn install_custom_event(
    c: &mut Context<'_>,
    data: RootId,
    event: RootId,
    prototype: RootId,
    length: RootId,
) -> Result<(), RootedError> {
    let custom = c.host_constructor_named(
        crate::host::shared_vm::operation!("customEventConstructor"),
        "CustomEvent",
    )?;
    install_members(
        c,
        custom,
        &[Member::Data(Key::Name("length"), DataValue::Capture(0))],
        Attrs::CONFIGURABLE,
        &[length],
    )?;
    c.set_prototype_rooted(custom, event)?;
    let custom_prototype = get(c, custom, "prototype")?;
    c.set_prototype_rooted(custom_prototype, prototype)?;
    install_members(
        c,
        custom_prototype,
        &[Member::accessor(
            "detail",
            crate::host::shared_vm::marked_operation!("customEventDetail"),
            None,
            0.0,
        )],
        Attrs::ENUMERABLE,
        &[],
    )?;
    install_tag_and_inspect(c, custom_prototype, "CustomEvent", None)?;
    put(c, data, "customEventCtor", custom)
}

/// `EventTarget` with its three methods, its tag and inspection, and the brand its
/// `isEventTarget` reads.
fn install_event_target(c: &mut Context<'_>, data: RootId) -> Result<(), RootedError> {
    let target = c.host_constructor_named(
        crate::host::shared_vm::operation!("eventTargetConstructor"),
        "EventTarget",
    )?;
    let target_prototype = get(c, target, "prototype")?;
    install_members(c, target_prototype, &TARGET_MEMBERS, Attrs::ENUMERABLE, &[])?;
    install_tag_and_inspect(
        c,
        target_prototype,
        "EventTarget",
        Some(crate::host::shared_vm::marked_operation!(
            "eventTargetInspect"
        )),
    )?;
    let brand = get(c, data, "brandKey")?;
    let yes = c.boolean(true);
    let brand_member = Member::Data(Key::Rooted(brand), DataValue::Capture(0));
    install_members(c, target, &[brand_member], Attrs::ENUMERABLE, &[yes])?;
    put(c, data, "eventTargetCtor", target)
}

/// A method on `Event.prototype` or `EventTarget.prototype` that reads its operation's data
/// from the member index `0`.
const fn event_method(name: &'static str, op: MarkedOperation) -> Member {
    Member::method(name, op, MethodData::Index(0.0))
}

/// A getter on `Event.prototype` reading `view`, with `setter` when the property is writable.
const fn event_view(
    name: &'static str,
    view: EventView,
    setter: Option<MarkedOperation>,
) -> Member {
    Member::accessor(
        name,
        marked_operation!("eventGet"),
        setter,
        view as u8 as f64,
    )
}

/// `Event.prototype`'s members in Node's order; accessor data indexes `EventView`.
const EVENT_MEMBERS: [Member; 17] = [
    event_method("initEvent", marked_operation!("eventInitEvent")),
    event_method(
        "stopImmediatePropagation",
        marked_operation!("eventStopImmediatePropagation"),
    ),
    event_method("preventDefault", marked_operation!("eventPreventDefault")),
    event_view("target", EventView::Target, None),
    event_view("currentTarget", EventView::CurrentTarget, None),
    event_view("srcElement", EventView::Target, None),
    event_view("type", EventView::Type, None),
    event_view("cancelable", EventView::Cancelable, None),
    event_view("defaultPrevented", EventView::DefaultPrevented, None),
    event_view("timeStamp", EventView::TimeStamp, None),
    event_method("composedPath", marked_operation!("eventComposedPath")),
    event_view(
        "returnValue",
        EventView::ReturnValue,
        Some(marked_operation!("eventSetReturnValue")),
    ),
    event_view("bubbles", EventView::Bubbles, None),
    event_view("composed", EventView::Composed, None),
    event_view("eventPhase", EventView::EventPhase, None),
    event_view(
        "cancelBubble",
        EventView::CancelBubble,
        Some(marked_operation!("eventSetCancelBubble")),
    ),
    event_method("stopPropagation", marked_operation!("eventStopPropagation")),
];

/// `EventTarget.prototype`'s methods in Node's order.
const TARGET_MEMBERS: [Member; 3] = [
    event_method(
        "addEventListener",
        marked_operation!("eventTargetAddEventListener"),
    ),
    event_method(
        "removeEventListener",
        marked_operation!("eventTargetRemoveEventListener"),
    ),
    event_method(
        "dispatchEvent",
        marked_operation!("eventTargetDispatchEvent"),
    ),
];
