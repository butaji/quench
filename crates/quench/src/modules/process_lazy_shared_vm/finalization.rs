//! `process.finalization`: `register`, `unregister` and the per-event listeners that run the
//! registered callbacks on `exit` and `beforeExit`.
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// The events `process.finalization` runs its callbacks on, with their listener names.
const FINALIZATION_EVENTS: [(&str, &str); 2] = [("exit", "onExit"), ("beforeExit", "onBeforeExit")];
const FINALIZATION_FUNCTIONS: [(&str, MarkedOperation, &str); 3] = [
    (
        "register",
        marked_operation!("processFinalizationRegister"),
        "process.finalization.register",
    ),
    (
        "registerBeforeExit",
        marked_operation!("processFinalizationRegisterBeforeExit"),
        "process.finalization.registerBeforeExit",
    ),
    (
        "unregister",
        marked_operation!("processFinalizationUnregister"),
        "process.finalization.unregister",
    ),
];
/// A finalization state's member holding an event's listener.
const LISTENER_SUFFIX: &str = "Listener";
/// The index of `unregister` in `FINALIZATION_FUNCTIONS`, whose experimental warning names it.
const UNREGISTER_FUNCTION: usize = 2;

/// `process.finalization`'s getter: what was assigned, else the finalization API made on
/// first read.
pub(crate) fn finalization_get(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let cell = c.host_function_data()?;
    let value = get(c, cell, "0")?;
    if !c
        .rooted_value(value)
        .is_some_and(|value| value.is_undefined())
    {
        return Ok(value);
    }
    let state = c.null_object_rooted()?;
    for (event, listener) in FINALIZATION_EVENTS {
        let entries = c.array_rooted(&[])?;
        let install_key = c.string_rooted(event);
        install_members(
            c,
            state,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[entries],
        )?;
        let name = c.string_rooted(event);
        let data = c.array_rooted(&[state, name])?;
        let function = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("processFinalizationRun"),
            listener,
            data,
        )?;
        let install_key = c.string_rooted(&format!("{event}{LISTENER_SUFFIX}"));
        install_members(
            c,
            state,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[function],
        )?;
    }
    let api = c.object_rooted()?;
    for (name, operation_name, _) in FINALIZATION_FUNCTIONS {
        let function = c.host_function_named_with_data(operation_name.id(), name, state)?;
        let install_key = c.string_rooted(name);
        install_members(
            c,
            api,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[function],
        )?;
    }
    install_members(
        c,
        cell,
        &[Member::Data(Key::Name("0"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[api],
    )?;
    Ok(api)
}

pub(crate) fn finalization_set(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let cell = c.host_function_data()?;
    let value = arg(c, args, 0);
    install_members(
        c,
        cell,
        &[Member::Data(Key::Name("0"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[value],
    )?;
    Ok(c.undefined())
}

fn listener(c: &mut Context<'_>, state: RootId, event: &str) -> Result<RootId, RootedError> {
    get(c, state, &format!("{event}{LISTENER_SUFFIX}"))
}

/// `register(obj, fn)` for `event`: `fn(obj, event)` runs on `event` while `obj` lives.
fn register(
    c: &mut Context<'_>,
    args: &[RootId],
    index: usize,
    event: &str,
) -> Result<RootId, RootedError> {
    super::super::process_warning_shared_vm::emit_experimental(c, FINALIZATION_FUNCTIONS[index].2)?;
    let target = arg(c, args, 0);
    crate::modules::util_shared_vm::validate_object(c, target, "obj")?;
    let callback = arg(c, args, 1);
    let state = c.host_function_data()?;
    let entries = get(c, state, event)?;
    let mut values = c.array_like_values_rooted(entries)?;
    if values.is_empty() {
        let process = process(c)?;
        let on = get(c, process, "on")?;
        let name = c.string_rooted(event);
        let listener = listener(c, state, event)?;
        c.call_rooted(on, process, &[name, listener])?;
    }
    let weak_ref = intrinsic(c, "WeakRef", None)?;
    let reference = c.construct_rooted(weak_ref, weak_ref, &[target])?;
    let entry = c.array_rooted(&[reference, callback])?;
    values.push(entry);
    let entries = c.array_rooted(&values)?;
    let install_key = c.string_rooted(event);
    install_members(
        c,
        state,
        &[Member::Data(
            Key::Rooted(install_key),
            DataValue::Capture(0),
        )],
        Attrs::ENUMERABLE,
        &[entries],
    )?;
    Ok(c.undefined())
}

pub(crate) fn finalization_register(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    register(c, args, 0, FINALIZATION_EVENTS[0].0)
}

pub(crate) fn finalization_register_before_exit(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    register(c, args, 1, FINALIZATION_EVENTS[1].0)
}

/// An entry's target while it lives, else `undefined`.
fn entry_target(c: &mut Context<'_>, entry: RootId) -> Result<RootId, RootedError> {
    let reference = get(c, entry, "0")?;
    let deref = intrinsic(c, "WeakRef", Some("deref"))?;
    c.call_rooted(deref, reference, &[])
}

/// `unregister(obj)`: drops every registration of `obj`, and an event's listener with its
/// last registration.
pub(crate) fn finalization_unregister(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    super::super::process_warning_shared_vm::emit_experimental(
        c,
        FINALIZATION_FUNCTIONS[UNREGISTER_FUNCTION].2,
    )?;
    let target = arg(c, args, 0);
    let state = c.host_function_data()?;
    for (event, _) in FINALIZATION_EVENTS {
        let entries = get(c, state, event)?;
        let values = c.array_like_values_rooted(entries)?;
        if values.is_empty() {
            continue;
        }
        let mut kept = Vec::with_capacity(values.len());
        for entry in values {
            let registered = entry_target(c, entry)?;
            if !c.strict_equal_rooted(registered, target)? {
                kept.push(entry);
            }
        }
        if kept.is_empty() {
            let process = process(c)?;
            let remove = get(c, process, "removeListener")?;
            let name = c.string_rooted(event);
            let listener = listener(c, state, event)?;
            c.call_rooted(remove, process, &[name, listener])?;
        }
        let kept = c.array_rooted(&kept)?;
        let install_key = c.string_rooted(event);
        install_members(
            c,
            state,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[kept],
        )?;
    }
    Ok(c.undefined())
}

/// An event's listener: each live registration's `fn(obj, event)`.
pub(crate) fn finalization_run(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let state = get(c, data, "0")?;
    let event = get(c, data, "1")?;
    let event_name = c.to_string(event)?;
    let entries = get(c, state, &event_name)?;
    let undefined = c.undefined();
    for entry in c.array_like_values_rooted(entries)? {
        let target = entry_target(c, entry)?;
        if c.rooted_value(target)
            .is_some_and(|value| value.is_undefined())
        {
            continue;
        }
        let callback = get(c, entry, "1")?;
        c.call_rooted(callback, undefined, &[target, event])?;
    }
    Ok(c.undefined())
}
