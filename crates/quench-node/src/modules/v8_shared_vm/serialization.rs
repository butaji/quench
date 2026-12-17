//! `node:v8` serialization: the default serializer and deserializer classes and host objects.

use crate::host::shared_vm::operation;
use crate::modules::event_target_shared_vm::Attrs;
use crate::modules::host_members;
use crate::modules::js::{arg, call_method, get, put, Context};
use quench_runtime::{RootId, RootedError};

/// `class Sub extends Base`: the constructor and prototype chains.
fn extend(c: &mut Context<'_>, class: RootId, base: RootId) -> Result<RootId, RootedError> {
    c.set_prototype_rooted(class, base)?;
    let prototype = get(c, class, "prototype")?;
    let base_prototype = get(c, base, "prototype")?;
    c.set_prototype_rooted(prototype, base_prototype)?;
    Ok(prototype)
}

fn serdes_class(c: &mut Context<'_>, name: &str) -> Result<RootId, RootedError> {
    let binding = crate::modules::serdes_shared_vm::binding(c)?;
    get(c, binding, name)
}

/// `new DefaultSerializer()`: a `Serializer` writing array buffer views as host objects.
pub(crate) fn default_serializer(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::serdes_shared_vm::serializer(c, receiver, &[])?;
    let yes = c.boolean(true);
    crate::modules::serdes_shared_vm::treat_views_as_host_objects(c, receiver, &[yes])?;
    Ok(receiver)
}

/// `new DefaultDeserializer(buffer)`.
pub(crate) fn default_deserializer(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::serdes_shared_vm::deserializer(c, receiver, args)
}

/// `DefaultSerializer.prototype._writeHostObject(view)`.
pub(crate) fn write_host_object(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let view = arg(c, args, 0);
    let output = crate::modules::serdes_shared_vm::serializer_output(c, receiver)?;
    if !crate::modules::serdes_shared_vm::write_view(c, &output, view)? {
        let detail =
            crate::modules::console_format_shared_vm::inspect(c, view, Default::default())?;
        let error_class = get(c, receiver, "_getDataCloneError")?;
        let message = c.string_rooted(&format!("Unserializable host object: {detail}"));
        let error = c.construct_rooted(error_class, error_class, &[message])?;
        return Err(c.throw(error));
    }
    Ok(c.undefined())
}

/// `DefaultDeserializer.prototype._readHostObject()`.
pub(crate) fn read_host_object(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let input = crate::modules::serdes_shared_vm::deserializer_input(c, receiver)?;
    let view = get(c, receiver, "buffer")?;
    let storage = c.buffer_storage_rooted(view)?;
    let Some(storage) = storage else {
        return Err(crate::modules::serdes_shared_vm::throw_error(
            c,
            crate::modules::serdes_shared_vm::DESERIALIZATION_ERROR,
        ));
    };
    match crate::modules::serdes_shared_vm::read_view(
        c,
        &input,
        storage.buffer,
        storage.byte_offset,
    )? {
        Some(view) => Ok(view),
        None => {
            let error = c.type_error_rooted("ctor is not a constructor")?;
            Err(c.throw(error))
        }
    }
}

/// `Deserializer.prototype.readRawBytes(length)`: a Buffer over the next `length` bytes.
pub(crate) fn read_raw_bytes(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let length = arg(c, args, 0);
    let offset = crate::modules::serdes_shared_vm::read_raw_bytes(c, receiver, &[length])?;
    let view = get(c, receiver, "buffer")?;
    let storage = c
        .buffer_storage_rooted(view)?
        .ok_or_else(|| RootedError::host("deserializer buffer is no view"))?;
    let offset = c.to_number(offset)? + storage.byte_offset as f64;
    let buffer = crate::modules::buffer_shared_vm::fast_buffer_constructor(c)?;
    let offset = c.number(offset);
    c.construct_rooted(buffer, buffer, &[storage.buffer, offset, length])
}

/// `Serializer.prototype._getDataCloneError`: the global `Error`, which a clone failure throws.
fn mark_data_clone_error(c: &mut Context<'_>, serializer: RootId) -> Result<(), RootedError> {
    let prototype = get(c, serializer, "prototype")?;
    let global = c.global_root()?;
    let error = get(c, global, "Error")?;
    put(c, prototype, "_getDataCloneError", error)
}

/// `Deserializer.prototype.readRawBytes`, the native raw-bytes reader.
fn define_read_raw_bytes(c: &mut Context<'_>, deserializer: RootId) -> Result<(), RootedError> {
    let prototype = get(c, deserializer, "prototype")?;
    let read = c.host_function_named(operation!("v8ReadRawBytes"), "readRawBytes")?;
    put(c, prototype, "readRawBytes", read)
}

/// The stock `Serializer` and `Deserializer` the default classes extend, marked and read-raw ready.
fn stock_serdes(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    let serializer = serdes_class(c, "Serializer")?;
    mark_data_clone_error(c, serializer)?;
    let deserializer = serdes_class(c, "Deserializer")?;
    define_read_raw_bytes(c, deserializer)?;
    Ok((serializer, deserializer))
}

/// The `classes` binding: the default serializer and deserializer, built on the stock ones.
pub(super) fn classes(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::modules::js::memo(c, "\0builtin:v8-classes", |c| {
        let classes = c.null_object_rooted()?;
        let (serializer, deserializer) = stock_serdes(c)?;
        for (name, operation, base, method, method_operation) in [
            (
                "DefaultSerializer",
                operation!("v8DefaultSerializer"),
                serializer,
                "_writeHostObject",
                operation!("v8WriteHostObject"),
            ),
            (
                "DefaultDeserializer",
                operation!("v8DefaultDeserializer"),
                deserializer,
                "_readHostObject",
                operation!("v8ReadHostObject"),
            ),
        ] {
            let class = c.host_constructor_named(operation, name)?;
            let prototype = extend(c, class, base)?;
            let key = c.string_rooted(method);
            host_members::method(
                c,
                prototype,
                key,
                method,
                method_operation,
                None,
                Attrs::HIDDEN,
            )?;
            put(c, classes, name, class)?;
        }
        put(c, classes, "Serializer", serializer)?;
        put(c, classes, "Deserializer", deserializer)?;
        Ok(classes)
    })
}

/// `serialize(value)`: the value through a `DefaultSerializer`, header first.
pub(crate) fn serialize(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = arg(c, args, 0);
    let classes = classes(c)?;
    let class = get(c, classes, "DefaultSerializer")?;
    let serializer = c.construct_rooted(class, class, &[])?;
    call_method(c, serializer, "writeHeader", &[])?;
    call_method(c, serializer, "writeValue", &[value])?;
    call_method(c, serializer, "releaseBuffer", &[])
}

/// `deserialize(buffer)`: the value a `DefaultDeserializer` reads after the header.
pub(crate) fn deserialize(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let buffer = arg(c, args, 0);
    let classes = classes(c)?;
    let class = get(c, classes, "DefaultDeserializer")?;
    let deserializer = c.construct_rooted(class, class, &[buffer])?;
    call_method(c, deserializer, "readHeader", &[])?;
    call_method(c, deserializer, "readValue", &[])
}
