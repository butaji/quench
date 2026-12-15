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
