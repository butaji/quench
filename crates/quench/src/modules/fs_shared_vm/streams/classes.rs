//! The `ReadStream` and `WriteStream` classes: constructors inheriting from `Readable` and
//! `Writable`, the prototype methods and accessors each installs, and the `autoClose`
//! accessors both share.

use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use super::construct::stream_class;
use super::{Slot, invalid_type, slot};
use crate::modules::js::{Context, Outcome, arg, get, put};
use crate::modules::stream_shared_vm::inherit;
use quench_runtime::{HostFunctionId, RootId, RootedError};

fn method(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    operation: HostFunctionId,
    enumerable: bool,
) -> Result<RootId, RootedError> {
    let function = c.host_function_named(operation, "")?;
    let key = c.string_rooted(name);
    let attrs = if enumerable { Attrs::ENUMERABLE } else { Attrs::HIDDEN };
    define_data(c, target, &[(Key::Rooted(key), function)], attrs)?;
    Ok(function)
}

/// An accessor as `ObjectDefineProperty` installs it: `autoClose` without `configurable`,
/// `pending` with it.
fn accessor(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    getter: HostFunctionId,
    setter: Option<HostFunctionId>,
    configurable: bool,
) -> Result<(), RootedError> {
    let getter = c.host_function_named(getter, "get")?;
    let setter = match setter {
        Some(operation) => c.host_function_named(operation, "set")?,
        None => c.undefined(),
    };
    let key = c.string_rooted(name);
    let fields = quench_runtime::DescriptorFields {
        get: Some(getter),
        set: Some(setter),
        enumerable: Some(false),
        configurable: Some(configurable),
        ..quench_runtime::DescriptorFields::default()
    };
    c.define_property_fields_rooted(target, key, fields)?;
    Ok(())
}

fn class(c: &mut Context<'_>, name: &str, operation: HostFunctionId, parent: &str) -> Outcome {
    let parent = stream_class(c, parent)?;
    let data = c.array_rooted(&[])?;
    let constructor = c.host_constructor_named_with_data(operation, name, data)?;
    put(c, data, "0", constructor)?;
    inherit(c, constructor, parent)?;
    Ok(constructor)
}

fn remember(c: &mut Context<'_>, key: &str, value: RootId) -> Result<(), RootedError> {
    let retained = c.retain(value)?;
    crate::modules::js::node_state(c)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(key.to_owned(), retained);
    Ok(())
}

/// The deprecated `open()` of a stream prototype, remembered under `key` for construction.
fn install_deprecated_open(
    c: &mut Context<'_>,
    prototype: RootId,
    key: &str,
) -> Result<(), RootedError> {
    let open = method(
        c,
        prototype,
        "open",
        crate::host::shared_vm::operation!("fsStreamDeprecatedOpen"),
        true,
    )?;
    remember(c, key, open)
}

/// `ReadStream.prototype`'s construction, reading, destruction and `close` methods.
fn install_read_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    method(
        c,
        prototype,
        "_construct",
        crate::host::shared_vm::operation!("fsStreamsReadConstruct"),
        true,
    )?;
    method(
        c,
        prototype,
        "_read",
        crate::host::shared_vm::operation!("fsStreamsReadRead"),
        true,
    )?;
    method(
        c,
        prototype,
        "_destroy",
        crate::host::shared_vm::operation!("fsStreamsDestroy"),
        true,
    )?;
    method(
        c,
        prototype,
        "close",
        crate::host::shared_vm::operation!("fsStreamsReadClose"),
        true,
    )?;
    Ok(())
}

/// `WriteStream.prototype`'s construction, writing, destruction and `close` methods.
fn install_write_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    method(
        c,
        prototype,
        "_construct",
        crate::host::shared_vm::operation!("fsStreamsWriteConstruct"),
        true,
    )?;
    method(
        c,
        prototype,
        "_write",
        crate::host::shared_vm::operation!("fsStreamsWriteWrite"),
        true,
    )?;
    method(
        c,
        prototype,
        "_writev",
        crate::host::shared_vm::operation!("fsStreamsWriteWritev"),
        true,
    )?;
    method(
        c,
        prototype,
        "_destroy",
        crate::host::shared_vm::operation!("fsStreamsDestroy"),
        true,
    )?;
    method(
        c,
        prototype,
        "close",
        crate::host::shared_vm::operation!("fsStreamsWriteClose"),
        true,
    )?;
    Ok(())
}

/// `fs.ReadStream`.
pub(crate) fn read_stream_class(c: &mut Context<'_>) -> Outcome {
    let constructor = class(
        c,
        "ReadStream",
        crate::host::shared_vm::operation!("fsStreamsRead"),
        "Readable",
    )?;
    let prototype = get(c, constructor, "prototype")?;
    accessor(
        c,
        prototype,
        "autoClose",
        crate::host::shared_vm::operation!("fsStreamsReadAutoClose"),
        Some(crate::host::shared_vm::operation!(
            "fsStreamsReadSetAutoClose"
        )),
        false,
    )?;
    install_deprecated_open(c, prototype, "\0fs:openReadFs")?;
    install_read_methods(c, prototype)?;
    accessor(
        c,
        prototype,
        "pending",
        crate::host::shared_vm::operation!("fsStreamPending"),
        None,
        true,
    )?;
    Ok(constructor)
}

/// `fs.WriteStream`.
pub(crate) fn write_stream_class(c: &mut Context<'_>) -> Outcome {
    let constructor = class(
        c,
        "WriteStream",
        crate::host::shared_vm::operation!("fsStreamsWrite"),
        "Writable",
    )?;
    let prototype = get(c, constructor, "prototype")?;
    accessor(
        c,
        prototype,
        "autoClose",
        crate::host::shared_vm::operation!("fsStreamsWriteAutoClose"),
        Some(crate::host::shared_vm::operation!(
            "fsStreamsWriteSetAutoClose"
        )),
        false,
    )?;
    install_deprecated_open(c, prototype, "\0fs:openWriteFs")?;
    install_write_methods(c, prototype)?;
    let end = get(c, prototype, "end")?;
    let key = c.string_rooted("destroySoon");
    define_data(c, prototype, &[(Key::Rooted(key), end)], Attrs::ENUMERABLE)?;
    accessor(
        c,
        prototype,
        "pending",
        crate::host::shared_vm::operation!("fsStreamPending"),
        None,
        true,
    )?;
    Ok(constructor)
}

fn require_stream(c: &mut Context<'_>, this: RootId, class: &str) -> Result<(), RootedError> {
    let key = slot(c, Slot::Fs)?;
    if c.is_object_rooted(this)? && c.has_property_rooted(this, key)? {
        return Ok(());
    }
    Err(invalid_type(
        c,
        this,
        "this",
        &format!("an instance of {class}"),
    ))
}

fn auto_close_state(c: &mut Context<'_>, this: RootId, writing: bool) -> Outcome {
    let (class, state) = if writing {
        ("WriteStream", "_writableState")
    } else {
        ("ReadStream", "_readableState")
    };
    require_stream(c, this, class)?;
    get(c, this, state)
}

/// The `autoClose` getter: the state's `autoDestroy`.
pub(crate) fn read_auto_close(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let state = auto_close_state(c, this, false)?;
    get(c, state, "autoDestroy")
}

pub(crate) fn set_read_auto_close(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let state = auto_close_state(c, this, false)?;
    let value = arg(c, args, 0);
    put(c, state, "autoDestroy", value)?;
    Ok(c.undefined())
}

pub(crate) fn write_auto_close(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let state = auto_close_state(c, this, true)?;
    get(c, state, "autoDestroy")
}

pub(crate) fn set_write_auto_close(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let state = auto_close_state(c, this, true)?;
    let value = arg(c, args, 0);
    put(c, state, "autoDestroy", value)?;
    Ok(c.undefined())
}
