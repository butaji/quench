//! The `keypress` events: decoding `data` into keys and emitting them.

use super::code_units::{char_length_at, decode_chunk, utf8_decoder};
use super::key_codes::{Decoded, Key, decode};
use super::slot::Slot;
use super::{text, units_of};
use crate::modules::js::{Context, Outcome, arg, captures, get_slot, is_undefined, put, put_slot};
use crate::modules::stream_shared_vm::{emit, listener_count, on, put_bool, remove_listener};
use quench_runtime::{RootId, RootedError};

/// `emitKeypressEvents(stream[, interface])`.
pub(crate) fn emit_keypress_events(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let stream = arg(c, args, 0);
    let interface = arg(c, args, 1);
    let interface = if is_undefined(c, interface) {
        c.object_rooted()?
    } else {
        interface
    };
    install_keypress_decoder(c, stream, interface)?;
    Ok(c.undefined())
}

pub(super) fn install_keypress_decoder(
    c: &mut Context<'_>,
    stream: RootId,
    interface: RootId,
) -> Result<(), RootedError> {
    if truthy_slot(c, stream, Slot::KeypressDecoder)? {
        return Ok(());
    }
    let decoder = utf8_decoder(c)?;
    put_slot(c, stream, Slot::KeypressDecoder, decoder)?;
    let pending = c.string_rooted("");
    put_slot(c, stream, Slot::EscapeDecoder, pending)?;
    let undefined = c.undefined();
    let environment = c.array_rooted(&[stream, interface, undefined, undefined])?;
    let data = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("readlineKeypressData"),
        "onData",
        environment,
    )?;
    let new_listener = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("readlineKeypressNewListener"),
        "onNewListener",
        environment,
    )?;
    put(c, environment, "2", data)?;
    put(c, environment, "3", new_listener)?;
    if listener_count(c, stream, "keypress")? > 0.0 {
        on(c, stream, "data", data)
    } else {
        on(c, stream, "newListener", new_listener)
    }
}

pub(super) fn truthy_slot(
    c: &mut Context<'_>,
    object: RootId,
    which: Slot,
) -> Result<bool, RootedError> {
    if !c.is_object_rooted(object)? {
        return Ok(false);
    }
    let value = get_slot(c, object, which)?;
    c.truthy_rooted(value)
}

/// The keypress `data` listener: decode keys while anyone listens for them.
pub(crate) fn keypress_data(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stream, interface, data, on_new_listener] = captures(c)?;
    let input = arg(c, args, 0);
    if listener_count(c, stream, "keypress")? <= 0.0 {
        remove_listener(c, stream, "data", data)?;
        on(c, stream, "newListener", on_new_listener)?;
        return Ok(c.undefined());
    }
    let decoder = get_slot(c, stream, Slot::KeypressDecoder)?;
    let units = decode_chunk(c, decoder, input)?;
    if units.is_empty() {
        return Ok(c.undefined());
    }
    let saw = c.boolean(char_length_at(&units, 0) == units.len());
    put_slot(c, interface, Slot::SawKeyPress, saw)?;
    put_bool(c, interface, "isCompletionEnabled", false)?;
    decode_characters(c, stream, interface, &units)?;
    Ok(c.undefined())
}

/// Feeds a chunk's characters to the decoder after the pending ones, emitting each key it
/// completes; the chunk's last character re-enables completion on the interface.
fn decode_characters(
    c: &mut Context<'_>,
    stream: RootId,
    interface: RootId,
    units: &[u16],
) -> Result<(), RootedError> {
    let pending = get_slot(c, stream, Slot::EscapeDecoder)?;
    let mut pending: Vec<char> =
        units_of(c, pending).map(|units| String::from_utf16_lossy(&units).chars().collect())?;
    let characters: Vec<char> = String::from_utf16_lossy(units).chars().collect();
    let count = characters.len();
    for (position, character) in characters.into_iter().enumerate() {
        if position + 1 == count {
            put_bool(c, interface, "isCompletionEnabled", true)?;
        }
        pending.push(character);
        while let Decoded::Key {
            key,
            length,
            escaped,
        } = decode(&pending)
        {
            let sequence: String = pending.drain(..length).collect();
            store_pending(c, stream, &pending)?;
            emit_key(c, stream, key, &sequence, escaped)?;
        }
    }
    store_pending(c, stream, &pending)
}

/// Keeps the characters that are not yet a key as the stream's escape decoder state.
fn store_pending(c: &mut Context<'_>, stream: RootId, pending: &[char]) -> Result<(), RootedError> {
    let remaining: String = pending.iter().collect();
    let remaining = text(c, &remaining);
    put_slot(c, stream, Slot::EscapeDecoder, remaining)
}

fn emit_key(
    c: &mut Context<'_>,
    stream: RootId,
    key: Key,
    sequence: &str,
    escaped: bool,
) -> Result<(), RootedError> {
    let named = key.name.is_some();
    let object = c.object_rooted()?;
    let sequence_value = text(c, sequence);
    put(c, object, "sequence", sequence_value)?;
    let name = match &key.name {
        Some(name) => text(c, name),
        None => c.undefined(),
    };
    put(c, object, "name", name)?;
    put_bool(c, object, "ctrl", key.ctrl)?;
    put_bool(c, object, "meta", key.meta)?;
    put_bool(c, object, "shift", key.shift)?;
    if let Some(code) = &key.code {
        let code = text(c, code);
        put(c, object, "code", code)?;
    }
    let units: Vec<u16> = sequence.encode_utf16().collect();
    if !units.is_empty() && (named || escaped) {
        let shown = if escaped {
            c.undefined()
        } else {
            sequence_value
        };
        emit(c, stream, "keypress", &[shown, object])?;
    } else if char_length_at(&units, 0) == units.len() {
        emit(c, stream, "keypress", &[sequence_value, object])?;
    }
    Ok(())
}

/// The keypress `newListener` listener: start decoding once a `keypress` listener comes.
pub(crate) fn keypress_new_listener(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [stream, _, on_data, listener] = captures(c)?;
    let event = arg(c, args, 0);
    if c.string_text(event)?.as_deref() == Some("keypress") {
        on(c, stream, "data", on_data)?;
        remove_listener(c, stream, "newListener", listener)?;
    }
    Ok(c.undefined())
}

#[cfg(test)]
mod tests {
    use super::{Decoded, decode};

    fn name(input: &str) -> (Option<String>, bool, bool, bool, usize) {
        let characters: Vec<char> = input.chars().collect();
        match decode(&characters) {
            Decoded::Key { key, length, .. } => (key.name, key.ctrl, key.meta, key.shift, length),
            Decoded::Incomplete => (None, false, false, false, 0),
        }
    }

    #[test]
    fn decodes_terminal_keys() {
        assert_eq!(name("a"), (Some("a".into()), false, false, false, 1));
        assert_eq!(name("A"), (Some("a".into()), false, false, true, 1));
        assert_eq!(name("\x03"), (Some("c".into()), true, false, false, 1));
        assert_eq!(name("\r"), (Some("return".into()), false, false, false, 1));
        assert_eq!(name("\x1b[A"), (Some("up".into()), false, false, false, 3));
        assert_eq!(
            name("\x1b[1;5C"),
            (Some("right".into()), true, false, false, 6)
        );
        assert_eq!(
            name("\x1b[3~"),
            (Some("delete".into()), false, false, false, 4)
        );
        assert_eq!(
            name("\x1bOH"),
            (Some("home".into()), false, false, false, 3)
        );
        assert_eq!(name("\x1bb"), (Some("b".into()), false, true, false, 2));
        assert_eq!(name("."), (None, false, false, false, 1));
        assert!(matches!(decode(&['\x1b', '[']), Decoded::Incomplete));
    }
}
