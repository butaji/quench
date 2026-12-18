use super::*;
use crate::heap::BufferState;
use crate::units::{HEXADECIMAL_RADIX, hex_value};

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const BASE64_URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
/// The value a byte outside an alphabet decodes to.
const NOT_IN_ALPHABET: u8 = u8::MAX;
/// The number of byte values, each with its own decoded value.
const BYTE_VALUES: usize = u8::MAX as usize + 1;

/// Each character's value by its byte, derived from the alphabet's characters at compile time.
const fn decode_values(characters: &[u8; 64]) -> [u8; 256] {
    let mut values = [NOT_IN_ALPHABET; BYTE_VALUES];
    let mut value = 0;
    while value < characters.len() {
        values[characters[value] as usize] = value as u8;
        value += 1;
    }
    values
}

/// One base64 alphabet: its characters by value, and the value of each byte (`NOT_IN_ALPHABET` if none).
#[derive(Clone, Copy)]
struct Alphabet {
    characters: &'static [u8; 64],
    values: &'static [u8; 256],
}

const BASE64_VALUES: [u8; 256] = decode_values(BASE64);
const BASE64_URL_VALUES: [u8; 256] = decode_values(BASE64_URL);
const STANDARD_ALPHABET: Alphabet = Alphabet {
    characters: BASE64,
    values: &BASE64_VALUES,
};
const URL_ALPHABET: Alphabet = Alphabet {
    characters: BASE64_URL,
    values: &BASE64_URL_VALUES,
};
/// Bits carried by one alphabet character: the alphabet has `2^CHARACTER_BITS` entries.
const CHARACTER_BITS: u32 = BASE64.len().ilog2();
/// Mask of one character's bits, once shifted down to the bottom of a word.
const CHARACTER_MASK: u32 = (1 << CHARACTER_BITS) - 1;
/// Bytes in a full group, which encodes to `CHARS_PER_GROUP` characters (RFC 4648).
const BYTES_PER_GROUP: usize = 3;
/// Bits in a packed full group.
const PACKED_GROUP_BITS: u32 = u8::BITS * BYTES_PER_GROUP as u32;
/// Characters in a full group.
const CHARS_PER_GROUP: usize = (PACKED_GROUP_BITS / CHARACTER_BITS) as usize;
use crate::units::HEX_DIGITS_PER_BYTE;
/// The padding character that fills the unused positions of a short group.
const PADDING: char = '=';
/// The form feed byte, which counts as ASCII whitespace.
const FORM_FEED: u8 = b'\x0c';

#[derive(Clone, Copy, PartialEq)]
enum LastChunk {
    Loose,
    Strict,
    StopBeforePartial,
}

#[derive(Clone, Copy)]
struct DecodeOptions {
    alphabet: Alphabet,
    last_chunk: LastChunk,
}

struct Decoded {
    bytes: Vec<u8>,
    read: usize,
    failed: bool,
}

impl Vm {
    pub(super) fn typed_array_base64_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::Uint8ArrayFromBase64 | Native::Uint8ArrayFromHex => {
                self.base64_from(p, native, args)
            }
            Native::Uint8ArraySetFromBase64 | Native::Uint8ArraySetFromHex => {
                self.base64_set_from(p, native, this, args)
            }
            Native::Uint8ArrayToBase64 | Native::Uint8ArrayToHex => {
                self.base64_to(p, native, this, args)
            }
            _ => unreachable!("base64 native dispatch is exhaustive"),
        }
    }

    /// `Uint8Array.fromBase64` and `fromHex`: a new array of the decoded bytes.
    fn base64_from(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let input = self.base64_input(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let decoded = if native == Native::Uint8ArrayFromBase64 {
            let options = self.base64_decode_options(p, args.get(1).copied())?;
            decode_base64(&input, options, usize::MAX)
        } else {
            decode_hex(&input, usize::MAX)
        };
        if decoded.failed {
            return self.syntax_error_result(p, "invalid base64/hex input");
        }
        let native_uint8_array = self.native_value(Native::Uint8Array);
        let target = self.construct_value(
            p,
            native_uint8_array,
            &[Value::number(decoded.bytes.len() as f64)],
        )?;
        self.validate_typed_array_result(p, target, decoded.bytes.len(), true)?;
        for (index, byte) in decoded.bytes.into_iter().enumerate() {
            self.typed_array_set(p, target, index, Value::number(byte as f64))?;
        }
        Ok(target)
    }

    /// `setFromBase64` and `setFromHex`: decodes into this array and reports read and written counts.
    fn base64_set_from(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (buffer, length) = self.uint8_base64_receiver(p, this)?;
        let input = self.base64_input(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        self.ensure_array_buffer_mutable(p, buffer)?;
        let decoded = if native == Native::Uint8ArraySetFromBase64 {
            let options = self.base64_decode_options(p, args.get(1).copied())?;
            self.ensure_array_buffer_attached(p, buffer)?;
            decode_base64(&input, options, length)
        } else {
            self.ensure_array_buffer_attached(p, buffer)?;
            decode_hex(&input, length)
        };
        for (index, byte) in decoded.bytes.iter().copied().enumerate() {
            self.typed_array_set(p, this, index, Value::number(byte as f64))?;
        }
        if decoded.failed {
            return self.syntax_error_result(p, "invalid base64/hex input");
        }
        let result = self.object();
        self.set_named(p, result, crate::vm::static_atoms::static_atom!("read"), Value::number(decoded.read as f64))?;
        self.set_named(
            p,
            result,
            crate::vm::static_atoms::static_atom!("written"),
            Value::number(decoded.bytes.len() as f64),
        )?;
        Ok(result)
    }

    /// `toBase64` and `toHex`: the array's bytes encoded as a string.
    fn base64_to(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (buffer, length) = self.uint8_base64_receiver(p, this)?;
        if native == Native::Uint8ArrayToHex {
            self.ensure_array_buffer_attached(p, buffer)?;
            let bytes = self.uint8_base64_bytes(this, length);
            return Ok(self.heap.alloc_string(
                bytes
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>()
                    .into(),
            ));
        }
        let options = args.first().copied().unwrap_or(Value::UNDEFINED);
        let (alphabet, omit_padding) = self.base64_encode_options(p, options)?;
        self.ensure_array_buffer_attached(p, buffer)?;
        let bytes = self.uint8_base64_bytes(this, length);
        let mut encoded = encode_base64(&bytes, alphabet);
        if omit_padding {
            encoded.truncate(encoded.trim_end_matches(PADDING).len());
        }
        Ok(self.heap.alloc_string(encoded.into()))
    }

    fn uint8_base64_bytes(&mut self, view: Value, length: usize) -> Vec<u8> {
        (0..length)
            .filter_map(|index| {
                self.typed_array_get(view, index)?
                    .as_number()
                    .map(|n| n as u8)
            })
            .collect()
    }

    fn uint8_base64_receiver(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
    ) -> Result<(Value, usize), JsError> {
        let Some(Cell::TypedArray { buffer, .. }) = self.heap.get(receiver).filter(|cell| {
            matches!(cell,
            Cell::TypedArray { object, .. } if object.native.kind() == TypedArrayKind::Uint8)
        }) else {
            return Err(self.expected_error(p, Expected::UintArrayBaseHexMethodRequiresAUintArrayReceiver));
        };
        let buffer = *buffer;
        let length = self.typed_array_length(receiver).unwrap_or_default();
        Ok((buffer, length))
    }

    fn ensure_array_buffer_mutable(
        &mut self,
        p: &ResidualProgram,
        buffer: Value,
    ) -> Result<(), JsError> {
        if matches!(
            self.heap.get(buffer),
            Some(Cell::ArrayBuffer {
                state: BufferState::Immutable,
                ..
            })
        ) {
            return Err(self.expected_error(p, Expected::UintArrayBufferIsImmutable));
        }
        Ok(())
    }

    fn ensure_array_buffer_attached(
        &mut self,
        p: &ResidualProgram,
        buffer: Value,
    ) -> Result<(), JsError> {
        if self.array_buffer_detached(buffer) {
            Err(self.expected_error(p, Expected::UintArrayBufferIsDetached))
        } else {
            Ok(())
        }
    }

    fn base64_input(&mut self, p: &ResidualProgram, value: Value) -> Result<String, JsError> {
        match self.heap.string(value) {
            Some(text) => Ok(text.to_string()),
            None => Err(self.expected_error(p, Expected::UintArrayBaseHexInputMustBeAString)),
        }
    }

    fn base64_option(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        name: &str,
    ) -> Result<Value, JsError> {
        if options.is_undefined() {
            return Ok(Value::UNDEFINED);
        }
        let object = self.box_object_or_type_error(p, options)?;
        let atom = self.intern_atom(name);
        self.get_property(p, object, atom)
    }

    fn base64_decode_options(
        &mut self,
        p: &ResidualProgram,
        options: Option<Value>,
    ) -> Result<DecodeOptions, JsError> {
        let options = options.unwrap_or(Value::UNDEFINED);
        let alphabet = self.base64_alphabet(p, options)?;
        let handling = self.base64_option(p, options, "lastChunkHandling")?;
        let last_chunk = if handling.is_undefined() {
            LastChunk::Loose
        } else {
            match self.base64_option_string(p, handling)?.as_str() {
                "loose" => LastChunk::Loose,
                "strict" => LastChunk::Strict,
                "stop-before-partial" => LastChunk::StopBeforePartial,
                _ => {
                    return Err(
                        self.expected_error(p, Expected::InvalidUintArrayLastChunkHandlingOption)
                    );
                }
            }
        };
        Ok(DecodeOptions {
            alphabet,
            last_chunk,
        })
    }

    fn base64_encode_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<(Alphabet, bool), JsError> {
        let alphabet = self.base64_alphabet(p, options)?;
        let omit = self.base64_option(p, options, "omitPadding")?;
        Ok((alphabet, self.truthy(omit)))
    }

    /// The `alphabet` option both directions share.
    fn base64_alphabet(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<Alphabet, JsError> {
        let alphabet = self.base64_option(p, options, "alphabet")?;
        if alphabet.is_undefined() {
            return Ok(STANDARD_ALPHABET);
        }
        match self.base64_option_string(p, alphabet)?.as_str() {
            "base64" => Ok(STANDARD_ALPHABET),
            "base64url" => Ok(URL_ALPHABET),
            _ => Err(self.expected_error(p, Expected::InvalidUintArrayAlphabetOption)),
        }
    }

    fn base64_option_string(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<String, JsError> {
        match self.heap.string(value) {
            Some(text) => Ok(text.to_string()),
            None => Err(self.expected_error(p, Expected::UintArrayOptionMustBeAString)),
        }
    }
}

fn alphabet_value(alphabet: &Alphabet, byte: u8) -> Option<u32> {
    match alphabet.values[usize::from(byte)] {
        NOT_IN_ALPHABET => None,
        value => Some(u32::from(value)),
    }
}

fn is_whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | FORM_FEED | b'\r')
}

fn skip_whitespace(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && is_whitespace(bytes[index]) {
        index += 1;
    }
    index
}

mod decode;
use decode::decode_base64;

fn decode_hex(input: &str, limit: usize) -> Decoded {
    let bytes = input.as_bytes();
    let mut decoded = Decoded {
        bytes: Vec::new(),
        read: 0,
        failed: false,
    };
    if !bytes.len().is_multiple_of(HEX_DIGITS_PER_BYTE) {
        decoded.failed = true;
        return decoded;
    }
    while decoded.read < bytes.len() && decoded.bytes.len() < limit {
        let (Some(high), Some(low)) = (
            hex_value(u16::from(bytes[decoded.read])),
            hex_value(u16::from(bytes[decoded.read + 1])),
        ) else {
            decoded.failed = true;
            break;
        };
        decoded.bytes.push(high * HEXADECIMAL_RADIX as u8 + low);
        decoded.read += HEX_DIGITS_PER_BYTE;
    }
    decoded
}

fn encode_base64(bytes: &[u8], alphabet: Alphabet) -> String {
    let mut output = String::new();
    for chunk in bytes.chunks(BYTES_PER_GROUP) {
        let word = chunk
            .iter()
            .fold(0u32, |word, &byte| word << u8::BITS | u32::from(byte))
            << (PACKED_GROUP_BITS - u8::BITS * chunk.len() as u32);
        let sextets = (chunk.len() as u32 * u8::BITS).div_ceil(CHARACTER_BITS) as usize;
        for index in 0..CHARS_PER_GROUP {
            if index < sextets {
                let shift = PACKED_GROUP_BITS - CHARACTER_BITS * (index as u32 + 1);
                let sextet = ((word >> shift) & CHARACTER_MASK) as usize;
                output.push(alphabet.characters[sextet] as char);
            } else {
                output.push(PADDING);
            }
        }
    }
    output
}
