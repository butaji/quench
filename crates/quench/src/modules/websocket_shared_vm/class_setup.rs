//! The `WebSocket` class over `EventTarget`: its constructor, prototype methods, accessors and
//! ready-state constants, built once per realm and the `WebSocket` global's initializer.

use super::*;
use crate::modules::event_target_shared_vm::{
    install_members, Attr, Attrs, DataValue, Key, Member as TableMember,
};
use crate::modules::host_members::function;
use crate::modules::js::node_state;
use quench_runtime::DescriptorFields;

/// The `builtin_cache` key of the class.
const CLASS: &str = "\0webSocket:class";

/// The ready states, by value.
const READY_STATES: [(&str, f64); 4] = [
    ("CONNECTING", CONNECTING),
    ("OPEN", OPEN),
    ("CLOSING", CLOSING),
    ("CLOSED", CLOSED),
];

/// The attributes a socket reads from its record, with the getter each one gets.
const PROTOTYPE_GETTERS: [(&str, Member); 5] = [
    ("readyState", Member::ReadyState),
    ("bufferedAmount", Member::BufferedAmount),
    ("url", Member::Url),
    ("extensions", Member::Extensions),
    ("protocol", Member::Protocol),
];

fn accessor(
    c: &mut Context<'_>,
    holder: RootId,
    name: &str,
    getter: RootId,
    setter: RootId,
) -> Result<(), RootedError> {
    let key = c.string_rooted(name);
    let fields = DescriptorFields {
        get: Some(getter),
        set: Some(setter),
        enumerable: Some(true),
        configurable: Some(true),
        ..Default::default()
    };
    c.define_property_fields_rooted(holder, key, fields)?;
    Ok(())
}

/// The class over `EventTarget`, built once.
pub(crate) fn class(c: &mut Context<'_>) -> Outcome {
    if let Some(class) = node_state(c)
        .borrow()
        .apis
        .builtin_cache
        .get(CLASS)
        .copied()
    {
        return Ok(class);
    }
    let class = c.with_startup_intrinsics(build_class)?;
    let retained = c.retain(class)?;
    node_state(c)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(CLASS.to_owned(), retained);
    Ok(class)
}

fn build_class(c: &mut Context<'_>) -> Outcome {
    let family = crate::modules::events_shared_vm::event_family(c)?;
    let target = get(c, family, "eventTargetCtor")?;
    let target_prototype = get(c, target, "prototype")?;
    let constructor = crate::modules::host_members::constructor(c, Member::Construct, INTERFACE)?;
    web::set_length(c, constructor, 1)?;
    let prototype = get(c, constructor, "prototype")?;
    install_members(
        c,
        constructor,
        &[TableMember::Data(
            Key::Name("prototype"),
            DataValue::Capture(0),
        )],
        Attrs::of(&[]),
        &[prototype],
    )?;
    install_methods(c, prototype)?;
    install_accessors(c, prototype)?;
    install_ready_states(c, prototype, constructor)?;
    c.set_prototype_rooted(prototype, target_prototype)?;
    c.set_prototype_rooted(constructor, target)?;
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let tag = get(c, symbol, "toStringTag")?;
    let name = c.string_rooted(INTERFACE);
    install_members(
        c,
        prototype,
        &[TableMember::Data(Key::Rooted(tag), DataValue::Capture(0))],
        Attrs::CONFIGURABLE,
        &[name],
    )?;
    Ok(constructor)
}

fn install_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for (name, member, length) in [("close", Member::Close, 0), ("send", Member::Send, 1)] {
        let method = web::method_function(c, member, name, length)?;
        let key = c.string_rooted(name);
        install_members(
            c,
            prototype,
            &[TableMember::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[method],
        )?;
    }
    Ok(())
}

/// The getters, the `on*` handler attributes and the `binaryType` accessor.
fn install_accessors(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for (name, member) in PROTOTYPE_GETTERS {
        let getter = web::method_function(c, member, &format!("get {name}"), 0)?;
        let undefined = c.undefined();
        accessor(c, prototype, name, getter, undefined)?;
    }
    for (index, (name, _)) in HANDLERS.iter().enumerate() {
        let index = c.number(index as f64);
        let getter = function(c, Member::GetHandler, &format!("get {name}"), &[index])?;
        let setter = function(c, Member::SetHandler, &format!("set {name}"), &[index])?;
        web::set_length(c, setter, 1)?;
        accessor(c, prototype, name, getter, setter)?;
    }
    let getter = web::method_function(c, Member::GetBinaryType, "get binaryType", 0)?;
    let setter = web::method_function(c, Member::SetBinaryType, "set binaryType", 1)?;
    accessor(c, prototype, "binaryType", getter, setter)
}

fn install_ready_states(
    c: &mut Context<'_>,
    prototype: RootId,
    constructor: RootId,
) -> Result<(), RootedError> {
    for holder in [prototype, constructor] {
        for (name, value) in READY_STATES {
            let value = c.number(value);
            let install_key = c.string_rooted(name);
            install_members(
                c,
                holder,
                &[TableMember::Data(
                    Key::Rooted(install_key),
                    DataValue::Capture(0),
                )],
                Attrs::of(&[Attr::Enumerable]),
                &[value],
            )?;
        }
    }
    Ok(())
}

/// The `WebSocket` global's lazy initializer.
pub(crate) fn initialize_global(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let class = class(c)?;
    let global = c.global_root()?;
    let key = c.string_rooted(INTERFACE);
    install_members(
        c,
        global,
        &[TableMember::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[class],
    )?;
    Ok(c.undefined())
}
