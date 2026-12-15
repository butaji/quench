//! An EventTarget's listener table: each type's list of records, the registration options,
//! the listener-limit warning and the count hook.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::target::target_table;
use super::*;

/// The listener options Node's `validateListenerOptions` derives.
pub(super) struct ListenerOptions {
    pub(super) once: bool,
    pub(super) capture: bool,
    pub(super) passive: bool,
    pub(super) resist: bool,
    pub(super) signal: RootId,
    pub(super) node_style: bool,
}

impl ListenerOptions {
    /// Options with every flag clear and no signal.
    pub(super) fn none(signal: RootId) -> Self {
        ListenerOptions {
            once: false,
            capture: false,
            passive: false,
            resist: false,
            signal,
            node_style: false,
        }
    }
}

/// The list root of `type` in `target`'s table, if any listener was ever kept for it.
pub(super) fn list_root(
    c: &mut Context<'_>,
    table: RootId,
    kind: RootId,
) -> Result<Option<RootId>, RootedError> {
    Ok(c.own_property_fields_rooted(table, kind)?
        .and_then(|fields| fields.value))
}

/// The records of a list, in order, skipping removed ones.
fn records(c: &mut Context<'_>, root: RootId) -> Result<Vec<RootId>, RootedError> {
    let mut found = Vec::new();
    let mut current = get(c, root, record::NEXT)?;
    while !is_undefined(c, current) {
        if !flag(c, current, record::REMOVED)? {
            found.push(current);
        }
        current = get(c, current, record::NEXT)?;
    }
    Ok(found)
}

/// The listeners of `kind` on EventTarget `target`, for `getEventListeners`.
pub(in crate::modules) fn listeners(
    c: &mut Context<'_>,
    target: RootId,
    kind: RootId,
) -> Result<Vec<RootId>, RootedError> {
    let Some(table) = slot(c, target, TARGET_SLOT)? else {
        return Ok(Vec::new());
    };
    let kind = to_dom_string(c, kind)?;
    let Some(root) = list_root(c, table, kind)? else {
        return Ok(Vec::new());
    };
    let mut listeners = Vec::new();
    for entry in records(c, root)? {
        listeners.push(get(c, entry, record::LISTENER)?);
    }
    Ok(listeners)
}

/// The listener options Node's `validateListenerOptions` derives from `options`: a boolean is
/// `capture`, absent or null registers plain, any other value must be an object.
pub(super) fn listener_options(
    c: &mut Context<'_>,
    options: RootId,
) -> Result<ListenerOptions, RootedError> {
    let undefined = c.undefined();
    if let Some(capture) = c.rooted_value(options).and_then(|value| value.as_bool()) {
        return Ok(ListenerOptions {
            capture,
            ..ListenerOptions::none(undefined)
        });
    }
    if is_nullish(c, options) {
        return Ok(ListenerOptions::none(undefined));
    }
    if !is_object_like(c, options)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, options, "options", "Object",
        )?);
    }
    let data = api(c)?;
    let resist_key = get(c, data, "resistKey")?;
    let resist = c.get_property_rooted(options, resist_key)?;
    let parsed = ListenerOptions {
        once: flag(c, options, "once")?,
        capture: flag(c, options, "capture")?,
        passive: flag(c, options, "passive")?,
        resist: c.truthy_rooted(resist)?,
        signal: get(c, options, "signal")?,
        node_style: false,
    };
    validate_signal_option(c, parsed.signal)?;
    Ok(parsed)
}

/// `options.signal`, when given, must be an AbortSignal.
fn validate_signal_option(c: &mut Context<'_>, signal: RootId) -> Result<(), RootedError> {
    if !is_undefined(c, signal)
        && !crate::modules::abort_controller_shared_vm::is_abort_signal(c, signal)?
    {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c,
            signal,
            "options.signal",
            "AbortSignal",
        )?);
    }
    Ok(())
}

/// Node's `validateEventListener`: a function or an object (whose `handleEvent` is read at
/// dispatch) registers; null and undefined have no effect.
pub(super) fn listener_registers(
    c: &mut Context<'_>,
    listener: RootId,
) -> Result<bool, RootedError> {
    if is_nullish(c, listener) {
        return Ok(false);
    }
    if is_object_like(c, listener)? {
        return Ok(true);
    }
    Err(crate::modules::util_shared_vm::argument_type_error(
        c,
        listener,
        "listener",
        "EventListener",
    )?)
}

/// `process.emitWarning(warning)`.
pub(in crate::modules) fn emit_warning(
    c: &mut Context<'_>,
    warning: RootId,
) -> Result<(), RootedError> {
    let process = node_state(c)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))?;
    let emit = get(c, process, "emitWarning")?;
    c.call_rooted(emit, process, &[warning])?;
    Ok(())
}

/// A warning `Error` named `name` with `fields` set on it.
pub(super) fn warning(
    c: &mut Context<'_>,
    name: &str,
    message: &str,
    fields: &[(&str, RootId)],
) -> Result<RootId, RootedError> {
    let warning = c.error_rooted(message)?;
    let name = c.string_rooted(name);
    put(c, warning, "name", name)?;
    for &(field, value) in fields {
        put(c, warning, field, value)?;
    }
    Ok(warning)
}

/// `kNewListener`: the first registration past the target's limit warns once.
fn new_listener(
    c: &mut Context<'_>,
    target: RootId,
    size: f64,
    kind: RootId,
) -> Result<(), RootedError> {
    let data = api(c)?;
    let max_key = get(c, data, "maxKey")?;
    let maximum = listener_maximum(c, target, max_key)?;
    let warned_key = get(c, data, "warnedKey")?;
    let warned = c.get_property_rooted(target, warned_key)?;
    if maximum <= 0.0 || size <= maximum || c.truthy_rooted(warned)? {
        return Ok(());
    }
    let yes = c.boolean(true);
    c.set_property_rooted(target, warned_key, yes, target)?;
    let subject = listener_subject(c, target)?;
    let kind_text = c.to_string(kind)?;
    let message = format!(
        "Possible EventTarget memory leak detected. {size} {kind_text} listeners added to {subject}. MaxListeners is {maximum}. Use events.setMaxListeners() to increase limit"
    );
    let count = c.number(size);
    let warning = warning(
        c,
        "MaxListenersExceededWarning",
        &message,
        &[("target", target), ("type", kind), ("count", count)],
    )?;
    emit_warning(c, warning)
}

/// The target's listener limit, read through `max_key`; a non-number reads as 0.
fn listener_maximum(
    c: &mut Context<'_>,
    target: RootId,
    max_key: RootId,
) -> Result<f64, RootedError> {
    let maximum = c.get_property_rooted(target, max_key)?;
    Ok(c.rooted_value(maximum)
        .and_then(|value| value.as_number())
        .unwrap_or_default())
}

/// The target as a leak warning names it: `[AbortSignal]`, else its constructor's name.
fn listener_subject(c: &mut Context<'_>, target: RootId) -> Result<String, RootedError> {
    if crate::modules::abort_controller_shared_vm::is_abort_signal(c, target)? {
        return Ok("[AbortSignal]".to_owned());
    }
    let constructor = get(c, target, "constructor")?;
    let name = get(c, constructor, "name")?;
    c.to_string(name)
}

/// A fresh listener record for `listener` carrying the registration's flags.
fn new_record(
    c: &mut Context<'_>,
    listener: RootId,
    options: &ListenerOptions,
) -> Result<RootId, RootedError> {
    let entry = c.null_object_rooted()?;
    put(c, entry, record::LISTENER, listener)?;
    put_flag(c, entry, record::ONCE, options.once)?;
    put_flag(c, entry, record::CAPTURE, options.capture)?;
    put_flag(c, entry, record::PASSIVE, options.passive)?;
    put_flag(c, entry, record::RESIST, options.resist)?;
    put_flag(c, entry, record::REMOVED, false)?;
    put_flag(c, entry, record::NODE_STYLE, options.node_style)?;
    Ok(entry)
}

/// `kind`'s list root, created empty (with `resist`) and kept in `table` when there is none.
fn list_root_or_new(
    c: &mut Context<'_>,
    table: RootId,
    kind: RootId,
    resist: bool,
) -> Result<RootId, RootedError> {
    if let Some(root) = list_root(c, table, kind)? {
        return Ok(root);
    }
    let root = c.null_object_rooted()?;
    let zero = c.number(0.0);
    put(c, root, record::SIZE, zero)?;
    put_flag(c, root, record::RESIST, resist)?;
    install_members(
        c,
        table,
        &[
            Member::Data(Key::Rooted(kind), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[root],
    )?;
    Ok(root)
}

/// The last record of `root`'s list, or `None` when `listener` with `capture` is registered.
fn tail_unless_registered(
    c: &mut Context<'_>,
    root: RootId,
    listener: RootId,
    capture: bool,
) -> Result<Option<RootId>, RootedError> {
    let mut last = root;
    loop {
        let next = get(c, last, record::NEXT)?;
        if is_undefined(c, next) {
            return Ok(Some(last));
        }
        let same = get(c, next, record::LISTENER)?;
        if c.strict_equal_rooted(same, listener)? && flag(c, next, record::CAPTURE)? == capture {
            return Ok(None);
        }
        last = next;
    }
}

/// Registers `listener` for `kind` on `target`'s `table` unless an equal registration
/// exists; returns whether it was added.
pub(super) fn add_listener(
    c: &mut Context<'_>,
    target: RootId,
    table: RootId,
    kind: RootId,
    listener: RootId,
    options: &ListenerOptions,
) -> Result<bool, RootedError> {
    let entry = new_record(c, listener, options)?;
    let root = list_root_or_new(c, table, kind, options.resist)?;
    let Some(last) = tail_unless_registered(c, root, listener, options.capture)? else {
        return Ok(false);
    };
    put(c, last, record::NEXT, entry)?;
    put(c, entry, record::PREVIOUS, last)?;
    let size = get(c, root, record::SIZE)?;
    let size = c.to_number(size)? + 1.0;
    let size_value = c.number(size);
    put(c, root, record::SIZE, size_value)?;
    new_listener(c, target, size, kind)?;
    listener_hook(c, target, kind, size)?;
    Ok(true)
}

/// Unlinks `entry` from its list (`Listener.remove`) and keeps the root's size; an emptied
/// type leaves the table.
pub(super) fn remove_record(
    c: &mut Context<'_>,
    target: RootId,
    table: RootId,
    kind: RootId,
    root: RootId,
    entry: RootId,
) -> Result<(), RootedError> {
    let previous = get(c, entry, record::PREVIOUS)?;
    let next = get(c, entry, record::NEXT)?;
    if !is_undefined(c, previous) {
        put(c, previous, record::NEXT, next)?;
    }
    if !is_undefined(c, next) {
        put(c, next, record::PREVIOUS, previous)?;
    }
    put_flag(c, entry, record::REMOVED, true)?;
    let size = get(c, root, record::SIZE)?;
    let size = c.to_number(size)? - 1.0;
    let size_value = c.number(size);
    put(c, root, record::SIZE, size_value)?;
    if size == 0.0 {
        c.delete_property_rooted(table, kind)?;
    }
    listener_hook(c, target, kind, size)
}

/// Removes the first record of `kind` on `target` whose listener and capture match.
pub(super) fn remove_listener(
    c: &mut Context<'_>,
    target: RootId,
    kind: RootId,
    listener: RootId,
    capture: bool,
) -> Result<(), RootedError> {
    let table = receiver_slot(c, target, TARGET_SLOT, "EventTarget")?;
    let Some(root) = list_root(c, table, kind)? else {
        return Ok(());
    };
    for entry in records(c, root)? {
        let same = get(c, entry, record::LISTENER)?;
        if c.strict_equal_rooted(same, listener)? && flag(c, entry, record::CAPTURE)? == capture {
            remove_record(c, target, table, kind, root, entry)?;
            break;
        }
    }
    Ok(())
}

/// Adds `listener` for `kind` on EventTarget `target` with `once` and `resist`, as the
/// public method would; used by host registrations (`events.addAbortListener`).
pub(super) fn add_host_listener(
    c: &mut Context<'_>,
    target: RootId,
    kind: &str,
    listener: RootId,
    once: bool,
    resist: bool,
) -> Result<(), RootedError> {
    let table = target_table(c, target)?;
    let kind = c.string_rooted(kind);
    let undefined = c.undefined();
    let options = ListenerOptions {
        once,
        resist,
        ..ListenerOptions::none(undefined)
    };
    add_listener(c, target, table, kind, listener, &options)?;
    Ok(())
}

/// Grows (`delta` 1) or shrinks (-1) `kind`'s listener count without a record, as Node's
/// event handler attribute does when its handler changes between function and not.
pub(super) fn adjust_size(
    c: &mut Context<'_>,
    target: RootId,
    kind: &str,
    delta: f64,
) -> Result<(), RootedError> {
    let table = receiver_slot(c, target, TARGET_SLOT, "EventTarget")?;
    let kind_value = c.string_rooted(kind);
    let Some(root) = list_root(c, table, kind_value)? else {
        return Ok(());
    };
    let size = get(c, root, record::SIZE)?;
    let size = c.to_number(size)? + delta;
    let size_value = c.number(size);
    put(c, root, record::SIZE, size_value)?;
    if delta > 0.0 {
        new_listener(c, target, size, kind_value)?;
    }
    Ok(())
}

/// The listener count of `kind` on `target`.
pub(crate) fn listener_count(
    c: &mut Context<'_>,
    target: RootId,
    kind: RootId,
) -> Result<f64, RootedError> {
    let table = receiver_slot(c, target, TARGET_SLOT, "NodeEventTarget")?;
    match list_root(c, table, kind)? {
        Some(root) => {
            let size = get(c, root, record::SIZE)?;
            c.to_number(size)
        }
        None => Ok(0.0),
    }
}

/// A target's listener hook (`kNewListener`/`kRemoveListener` overridden by
/// `setupPortReferencing`): called with `(type, size)` after `kind`'s count changes.
fn listener_hook(
    c: &mut Context<'_>,
    target: RootId,
    kind: RootId,
    size: f64,
) -> Result<(), RootedError> {
    let data = api(c)?;
    let key = get(c, data, LISTENER_HOOK_SLOT)?;
    let hook = c.get_property_rooted(target, key)?;
    if !c.is_callable_rooted(hook)? {
        return Ok(());
    }
    let size = c.number(size);
    c.call_rooted(hook, target, &[kind, size])?;
    Ok(())
}
