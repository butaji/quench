//! Unsigned LEB128 varints: seven payload bits per byte, least significant group first, with
//! the high bit set on every byte but the last.

extern crate alloc;
use self::alloc::vec::Vec;

/// The payload bits of one byte.
pub const PAYLOAD_BITS: u32 = 7;
/// The payload mask of one byte.
pub const PAYLOAD_MASK: u8 = 0x7f;
/// The continuation bit: set on every byte but the last.
pub const CONTINUATION: u8 = 0x80;

/// Appends the varint of `value` to `output`.
pub fn put_uleb(output: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value as u8) & PAYLOAD_MASK;
        value >>= PAYLOAD_BITS;
        if value == 0 {
            output.push(byte);
            return;
        }
        output.push(byte | CONTINUATION);
    }
}

/// The number of bytes the varint of `value` takes.
pub fn uleb_len(mut value: u64) -> usize {
    let mut length = 1;
    while value >> PAYLOAD_BITS != 0 {
        value >>= PAYLOAD_BITS;
        length += 1;
    }
    length
}

/// Decodes the varint at `*position`, advancing `*position` past the bytes it reads. Reads stop
/// before the first group whose shift reaches `max_bits`, and at the end of `bytes`; the flag is
/// `true` only when the varint's last byte was read. Bits past `max_bits` are dropped.
pub fn get_uleb(bytes: &[u8], position: &mut usize, max_bits: u32) -> (u64, bool) {
    let mut value = 0u64;
    let mut shift = 0u32;
    loop {
        let Some(&byte) = bytes.get(*position) else {
            return (value, false);
        };
        if shift >= max_bits {
            return (value, false);
        }
        value |= u64::from(byte & PAYLOAD_MASK).checked_shl(shift).unwrap_or(0);
        shift += PAYLOAD_BITS;
        *position += 1;
        if byte & CONTINUATION == 0 {
            return (value, true);
        }
    }
}
