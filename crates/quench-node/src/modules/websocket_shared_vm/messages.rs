//! Messages: the `send(data)` method's frame, and the `message` event a complete frame delivers.

use super::*;
use quench_runtime::ValueType;

/// The `send(data)` method: a text or binary frame, once the socket is open.
pub(super) fn send_data(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let state = slots(c, this)?;
    if args.is_empty() {
        let error = c.type_error_rooted("WebSocket.send: 1 argument required, but 0 found.")?;
        return Err(c.throw(error));
    }
    if num(c, state, STATE)? == CONNECTING {
        return Err(dom_exception(
            c,
            "Sent before connected.",
            "InvalidStateError",
        ));
    }
    if num(c, state, STATE)? != OPEN {
        return Ok(c.undefined());
    }
    let (opcode, bytes) = payload(c, args[0])?;
    send_frame(c, state, opcode, &bytes)?;
    Ok(c.undefined())
}

/// The bytes `send(data)` sends, and whether they are text.
fn payload(c: &mut Context<'_>, data: RootId) -> Result<(u8, Vec<u8>), RootedError> {
    if matches!(c.value_type_rooted(data), Some(ValueType::String)) {
        let units = c.to_string_code_units(data)?;
        return Ok((TEXT, String::from_utf16_lossy(&units).into_bytes()));
    }
    if crate::modules::blob_shared_vm::is_blob(c, data)? {
        return Ok((
            BINARY,
            crate::modules::blob_shared_vm::chunks(c, data)?.concat(),
        ));
    }
    if c.has_builtin_brand_rooted(data, quench_runtime::BuiltinBrand::ArrayBufferView)? {
        return Ok((BINARY, c.view_bytes_rooted(data).unwrap_or_default()));
    }
    if c.has_builtin_brand_rooted(data, quench_runtime::BuiltinBrand::AnyArrayBuffer)? {
        return Ok((
            BINARY,
            c.with_buffer_bytes_rooted(data, <[u8]>::to_vec)
                .unwrap_or_default(),
        ));
    }
    let units = c.to_string_code_units(data)?;
    Ok((TEXT, String::from_utf16_lossy(&units).into_bytes()))
}

/// A complete message's `message` event.
pub(super) fn deliver(
    c: &mut Context<'_>,
    state: RootId,
    opcode: u8,
    payload: Vec<u8>,
) -> Result<(), RootedError> {
    if num(c, state, STATE)? != OPEN {
        return Ok(());
    }
    let data = if opcode == TEXT {
        match String::from_utf8(payload) {
            Ok(text) => c.string_rooted(&text),
            Err(_) => return fail(c, state, "Invalid UTF-8 text."),
        }
    } else {
        let binary_type = get(c, state, BINARY_TYPE)?;
        if c.to_string(binary_type)? == BINARY_TYPES[0] {
            crate::modules::blob_shared_vm::from_bytes(c, payload, "")?
        } else {
            let view = c.uint8_array_from_rooted(payload)?;
            get(c, view, "buffer")?
        }
    };
    let url = get(c, state, URL)?;
    let url = c.to_string(url)?;
    let origin = url::Url::parse(&url)
        .map(|url| url.origin().ascii_serialization())
        .unwrap_or_default();
    let origin = c.string_rooted(&origin);
    let init = literal(c, &["data", "origin"], &[data, origin])?;
    let event = events::create(c, Event::Message, "message", init)?;
    dispatch(c, state, event)
}
