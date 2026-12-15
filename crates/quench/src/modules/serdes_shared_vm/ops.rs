//! The `Serializer` and `Deserializer` prototype operations over the parent's handle
//! table, and the scripted delegates that call back into the JavaScript objects.

use super::*;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_coded};

/// `SerializerContext` as V8's delegate.
struct ScriptedSerializer {
    receiver: RootId,
}

impl SerializerDelegate for ScriptedSerializer {
    fn write_host_object(
        &mut self,
        c: &mut Context<'_>,
        _: &WireOutput,
        object: RootId,
    ) -> Result<Option<RootId>, RootedError> {
        match method(c, self.receiver, "_writeHostObject")? {
            Some(write) => c.call_rooted(write, self.receiver, &[object]).map(|_| None),
            // V8's default delegate.
            None => {
                let message = format!(
                    "{} could not be cloned.",
                    c.clone_description_rooted(object)
                );
                Err(throw_error(c, &message))
            }
        }
    }

    fn shared_array_buffer_id(
        &mut self,
        c: &mut Context<'_>,
        buffer: RootId,
    ) -> Result<u32, RootedError> {
        match method(c, self.receiver, "_getSharedArrayBufferId")? {
            Some(get) => {
                let id = c.call_rooted(get, self.receiver, &[buffer])?;
                uint32(c, id)
            }
            None => {
                let message = format!(
                    "{} could not be cloned.",
                    c.clone_description_rooted(buffer)
                );
                Err(throw_error(c, &message))
            }
        }
    }

    fn data_clone_error(&mut self, c: &mut Context<'_>, message: &str) -> RootedError {
        let message = c.string_rooted(message);
        let error = method(c, self.receiver, "_getDataCloneError")
            .and_then(|get| {
                get.ok_or_else(|| RootedError::host("_getDataCloneError is not a function"))
            })
            .and_then(|get| c.call_rooted(get, self.receiver, &[message]));
        match error {
            Ok(error) => c.throw(error),
            Err(error) => error,
        }
    }
}

/// `DeserializerContext` as V8's delegate.
struct ScriptedDeserializer {
    receiver: RootId,
}

impl DeserializerDelegate for ScriptedDeserializer {
    fn read_host_object(
        &mut self,
        c: &mut Context<'_>,
        _: &SharedWireInput,
    ) -> Result<HostObjectRead<RootId>, RootedError> {
        let Some(read) = method(c, self.receiver, "_readHostObject")? else {
            return Err(throw_error(c, DESERIALIZATION_ERROR));
        };
        let object = c.call_rooted(read, self.receiver, &[])?;
        let is_object = c.rooted_value(object).is_some_and(|value| value.is_heap())
            && c.string_text(object)?.is_none();
        if !is_object {
            let error = c.type_error_rooted("readHostObject must return an object")?;
            return Err(c.throw(error));
        }
        Ok(HostObjectRead::Object(object))
    }

    fn shared_array_buffer(&mut self, c: &mut Context<'_>, _: u32) -> Result<RootId, RootedError> {
        Err(throw_error(c, DESERIALIZATION_ERROR))
    }
}

/// Run `operation` with the handle's serializer taken out of the table, so hooks that
/// re-enter the binding see it busy rather than borrowed.
fn with_serializer<T>(
    c: &mut Context<'_>,
    receiver: RootId,
    operation: impl FnOnce(&mut Context<'_>, &mut ValueSerializer) -> Result<T, RootedError>,
) -> Result<T, RootedError> {
    let id = handle(c, receiver)?;
    let taken = state(c)
        .borrow_mut()
        .modules
        .serdes
        .serializers
        .get_mut(&id)
        .and_then(|entry| entry.serializer.take());
    let Some(mut serializer) = taken else {
        return Err(throw_error(c, "Serializer is busy or released"));
    };
    let result = operation(c, &mut serializer);
    match state(c)
        .borrow_mut()
        .modules
        .serdes
        .serializers
        .get_mut(&id)
    {
        Some(entry) => entry.serializer = Some(serializer),
        None => drop(serializer),
    }
    result
}

fn with_deserializer<T>(
    c: &mut Context<'_>,
    receiver: RootId,
    operation: impl FnOnce(&mut Context<'_>, &mut ValueDeserializer) -> Result<T, RootedError>,
) -> Result<T, RootedError> {
    let id = handle(c, receiver)?;
    let taken = state(c)
        .borrow_mut()
        .modules
        .serdes
        .deserializers
        .get_mut(&id)
        .and_then(|entry| entry.deserializer.take());
    let Some(mut deserializer) = taken else {
        return Err(throw_error(c, "Deserializer is busy or released"));
    };
    let result = operation(c, &mut deserializer);
    match state(c)
        .borrow_mut()
        .modules
        .serdes
        .deserializers
        .get_mut(&id)
    {
        Some(entry) => entry.deserializer = Some(deserializer),
        None => drop(deserializer),
    }
    result
}

pub(crate) fn write_header(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    with_serializer(c, receiver, |_, serializer| {
        serializer.write_header();
        Ok(())
    })?;
    Ok(c.undefined())
}

/// `writeValue(value)`: true once written; exceptions propagate.
pub(crate) fn write_value(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = arg(c, args, 0);
    with_serializer(c, receiver, |c, serializer| {
        c.serializer_write_value(serializer, value, &mut ScriptedSerializer { receiver })
    })?;
    Ok(c.boolean(true))
}

/// `releaseBuffer()`: the bytes written so far as a Buffer; the serializer starts over.
pub(crate) fn release_buffer(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let output = serializer_output(c, receiver)?;
    crate::modules::buffer_shared_vm::from_vec(c, output.take())
}

pub(crate) fn transfer_array_buffer(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = arg(c, args, 0);
    let id = uint32(c, id)?;
    let buffer = arg(c, args, 1);
    let accepted = with_serializer(c, receiver, |c, serializer| {
        c.serializer_transfer_array_buffer(serializer, id, buffer)
    })?;
    if !accepted {
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_ARG_TYPE,
            "arrayBuffer must be an ArrayBuffer",
        ));
    }
    Ok(c.undefined())
}

pub(crate) fn write_uint32(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let output = serializer_output(c, receiver)?;
    let value = arg(c, args, 0);
    let value = uint32(c, value)?;
    quench_runtime::write_uint32(&output, value);
    Ok(c.undefined())
}

pub(crate) fn write_uint64(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let output = serializer_output(c, receiver)?;
    let (hi, lo) = (arg(c, args, 0), arg(c, args, 1));
    let (hi, lo) = (uint32(c, hi)?, uint32(c, lo)?);
    quench_runtime::write_uint64(&output, (u64::from(hi) << u32::BITS) | u64::from(lo));
    Ok(c.undefined())
}

pub(crate) fn write_double(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let output = serializer_output(c, receiver)?;
    let value = arg(c, args, 0);
    let value = c.to_number(value)?;
    quench_runtime::write_double(&output, value);
    Ok(c.undefined())
}

pub(crate) fn write_raw_bytes(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let output = serializer_output(c, receiver)?;
    let view = arg(c, args, 0);
    let Some(bytes) = view_bytes(c, view)? else {
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_ARG_TYPE,
            "source must be a TypedArray or a DataView",
        ));
    };
    quench_runtime::write_raw_bytes(&output, &bytes);
    Ok(c.undefined())
}

pub(crate) fn treat_views_as_host_objects(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let mode = arg(c, args, 0);
    let mode = c.truthy_rooted(mode)?;
    with_serializer(c, receiver, |_, serializer| {
        serializer.set_treat_array_buffer_views_as_host_objects(mode);
        Ok(())
    })?;
    Ok(c.undefined())
}

pub(crate) fn read_header(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    with_deserializer(c, receiver, |c, deserializer| {
        c.deserializer_read_header(deserializer)
    })?;
    Ok(c.boolean(true))
}

pub(crate) fn read_value(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    with_deserializer(c, receiver, |c, deserializer| {
        c.deserializer_read_value(deserializer, &mut ScriptedDeserializer { receiver })
    })
}

pub(crate) fn receive_array_buffer(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = arg(c, args, 0);
    let id = uint32(c, id)?;
    let buffer = arg(c, args, 1);
    let accepted = with_deserializer(c, receiver, |c, deserializer| {
        c.deserializer_transfer_array_buffer(deserializer, id, buffer)
    })?;
    if !accepted {
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_ARG_TYPE,
            "arrayBuffer must be an ArrayBuffer or SharedArrayBuffer",
        ));
    }
    Ok(c.undefined())
}

pub(crate) fn wire_format_version(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let input = deserializer_input(c, receiver)?;
    let version = input.borrow().version();
    Ok(c.number(f64::from(version)))
}

pub(crate) fn read_uint32(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let input = deserializer_input(c, receiver)?;
    let value = input.borrow_mut().read_uint32();
    match value {
        Some(value) => Ok(c.number(f64::from(value))),
        None => Err(throw_error(c, "ReadUint32() failed")),
    }
}

/// `readUint64()`: `[hi, lo]`.
pub(crate) fn read_uint64(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let input = deserializer_input(c, receiver)?;
    let value = input.borrow_mut().read_uint64();
    let Some(value) = value else {
        return Err(throw_error(c, "ReadUint64() failed"));
    };
    let hi = c.number(f64::from((value >> u32::BITS) as u32));
    let lo = c.number(f64::from(value as u32));
    c.array_rooted(&[hi, lo])
}

pub(crate) fn read_double(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let input = deserializer_input(c, receiver)?;
    let value = input.borrow_mut().read_double();
    match value {
        Some(value) => Ok(c.number(value)),
        None => Err(throw_error(c, "ReadDouble() failed")),
    }
}

/// `_readRawBytes(length)`: the bytes' offset in the deserializer's buffer.
pub(crate) fn read_raw_bytes(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let input = deserializer_input(c, receiver)?;
    let length = arg(c, args, 0);
    let length = c.to_number(length)?;
    let offset = if length.is_finite() && length >= 0.0 {
        input.borrow_mut().read_raw(length as usize)
    } else {
        None
    };
    match offset {
        Some(offset) => Ok(c.number(offset as f64)),
        None => Err(throw_error(c, "ReadRawBytes() failed")),
    }
}
