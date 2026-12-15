//! The DOM event family's classes and the globals that name them, defined lazily on first use.

use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::js::{Context, get};
use quench_runtime::{RootId, RootedError};

/// The globals the messaging installer defines, in definition order.
pub(crate) const MESSAGING_GLOBALS: &[&str] =
    &["MessagePort", "MessageChannel", "BroadcastChannel"];
/// The DOM event family's globals, in definition order, with the data member holding each.
const EVENT_CLASSES: [(&str, &str); 6] = [
    ("DOMException", "domExceptionCtor"),
    ("AbortSignal", "abortSignalCtor"),
    ("AbortController", "abortControllerCtor"),
    ("Event", "eventCtor"),
    ("EventTarget", "eventTargetCtor"),
    ("CustomEvent", "customEventCtor"),
];
pub(crate) const EVENT_GLOBALS: &[&str] = &{
    let mut names = [""; EVENT_CLASSES.len()];
    let mut index = 0;
    while index < names.len() {
        names[index] = EVENT_CLASSES[index].0;
        index += 1;
    }
    names
};

/// The DOM event family, built once into the event group's data.
pub(crate) fn event_family(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let data = crate::modules::event_target_shared_vm::api(context)?;
    let built = get(context, data, "eventTargetCtor")?;
    if !context.is_callable_rooted(built)? {
        crate::modules::dom_exception_shared_vm::class(context)?;
        crate::modules::event_target_shared_vm::install(context, data)?;
        crate::modules::abort_controller_shared_vm::install(context, data)?;
    }
    Ok(data)
}

/// The lazy globals' initializer: defines the DOM event family's classes.
pub(crate) fn initialize_event_globals(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = event_family(context)?;
    let global = context.global_root()?;
    let mut members = Vec::with_capacity(EVENT_CLASSES.len());
    let mut classes = Vec::with_capacity(EVENT_CLASSES.len());
    for (name, member) in EVENT_CLASSES {
        classes.push(get(context, data, member)?);
        members.push(Member::Data(
            Key::Name(name),
            DataValue::Capture(classes.len() - 1),
        ));
    }
    install_members(context, global, &members, Attrs::HIDDEN, &classes)?;
    Ok(context.undefined())
}
