//! UTF-8 bytes to UTF-16 code units by the Encoding Standard's decoder, which Node's
//! StringDecoder follows: one U+FFFD per maximal invalid subpart, and a sequence a chunk's end
//! cuts held in the state until the next chunk completes it or the input ends. It runs in the
//! residual support object, which links no `core` code that does not inline: no panics, no
//! out-of-line calls.

const REPLACEMENT: u16 = char::REPLACEMENT_CHARACTER as u16;
/// A continuation byte's bounds, its payload bits and their count.
const CONTINUATION_LOWER: u8 = 0x80;
const CONTINUATION_UPPER: u8 = 0xBF;
const CONTINUATION_BITS: u8 = 0x3F;
const CONTINUATION_SHIFT: u32 = 6;
/// The first code point past the Basic Multilingual Plane, and a surrogate pair's halves.
const SUPPLEMENTARY: u32 = 0x1_0000;
const HIGH_SURROGATE: u32 = 0xD800;
const LOW_SURROGATE: u32 = 0xDC00;
const SURROGATE_BITS: u32 = 10;
const SURROGATE_MASK: u32 = (1 << SURROGATE_BITS) - 1;

/// The decoder's state: the continuation bytes the sequence still needs, the code point's bits so
/// far, and the bounds the next byte must fall in.
pub(super) struct Utf8 {
    needed: u8,
    point: u32,
    lower: u8,
    upper: u8,
}

impl Utf8 {
    pub(super) const START: Self = Self {
        needed: 0,
        point: 0,
        lower: CONTINUATION_LOWER,
        upper: CONTINUATION_UPPER,
    };

    /// Writes the units of `bytes` from `out`, returning their count: at most one more than the
    /// bytes (a sequence the last chunk cut that this chunk's first byte breaks).
    ///
    /// # Safety
    /// `out` has room for `bytes.len() + 1` units.
    pub(super) unsafe fn decode(&mut self, bytes: &[u8], out: *mut u16) -> usize {
        let mut written = 0;
        for &byte in bytes {
            if self.needed == 0 && byte < CONTINUATION_LOWER {
                // SAFETY: the caller's room; each byte writes at most one unit here.
                unsafe { *out.add(written) = u16::from(byte) };
                written += 1;
                continue;
            }
            // SAFETY: the caller's room, as above.
            written += unsafe { self.step(byte, out.add(written)) };
        }
        written
    }

    /// The input's end: a cut sequence is one U+FFFD (StringDecoder's `end`).
    pub(super) fn end(&mut self) -> Option<u16> {
        let cut = self.needed > 0;
        *self = Self::START;
        cut.then_some(REPLACEMENT)
    }

    /// One byte that is not ASCII outside a sequence: writes the units it completes from `out`.
    unsafe fn step(&mut self, byte: u8, out: *mut u16) -> usize {
        if self.needed == 0 {
            return match self.lead(byte) {
                true => 0,
                // SAFETY: the caller's room.
                false => unsafe { put(out, REPLACEMENT) },
            };
        }
        if !(self.lower..=self.upper).contains(&byte) {
            *self = Self::START;
            // SAFETY: the caller's room: the broken sequence's U+FFFD, then the byte's own unit
            // (an ASCII byte's, a lead's none, or another U+FFFD).
            let broken = unsafe { put(out, REPLACEMENT) };
            return broken + unsafe { self.decode(&[byte], out.add(broken)) };
        }
        (self.lower, self.upper) = (CONTINUATION_LOWER, CONTINUATION_UPPER);
        self.point = (self.point << CONTINUATION_SHIFT) | u32::from(byte & CONTINUATION_BITS);
        self.needed -= 1;
        match self.needed {
            // SAFETY: the caller's room.
            0 => unsafe { put_point(out, self.point) },
            _ => 0,
        }
    }

    /// Starts the sequence `byte` leads, with the bounds its second byte must fall in (no
    /// overlong form, surrogate or point past U+10FFFF); false where `byte` leads none.
    fn lead(&mut self, byte: u8) -> bool {
        let (needed, bits, lower, upper) = match byte {
            0xC2..=0xDF => (1, 0x1F, CONTINUATION_LOWER, CONTINUATION_UPPER),
            0xE0 => (2, 0x0F, 0xA0, CONTINUATION_UPPER),
            0xED => (2, 0x0F, CONTINUATION_LOWER, 0x9F),
            0xE1..=0xEF => (2, 0x0F, CONTINUATION_LOWER, CONTINUATION_UPPER),
            0xF0 => (3, 0x07, 0x90, CONTINUATION_UPPER),
            0xF4 => (3, 0x07, CONTINUATION_LOWER, 0x8F),
            0xF1..=0xF3 => (3, 0x07, CONTINUATION_LOWER, CONTINUATION_UPPER),
            _ => return false,
        };
        *self = Self { needed, point: u32::from(byte & bits), lower, upper };
        true
    }
}

/// Writes `unit` at `out`: one unit.
unsafe fn put(out: *mut u16, unit: u16) -> usize {
    // SAFETY: the caller's room.
    unsafe { *out = unit };
    1
}

/// Writes code point `point`'s UTF-16 units at `out`: one, or a surrogate pair past the Basic
/// Multilingual Plane (four bytes made it, so the pair fits the room).
unsafe fn put_point(out: *mut u16, point: u32) -> usize {
    if point < SUPPLEMENTARY {
        // SAFETY: the caller's room.
        return unsafe { put(out, point as u16) };
    }
    let offset = point - SUPPLEMENTARY;
    // SAFETY: the caller's room.
    unsafe {
        *out = (HIGH_SURROGATE | (offset >> SURROGATE_BITS)) as u16;
        *out.add(1) = (LOW_SURROGATE | (offset & SURROGATE_MASK)) as u16;
    }
    2
}
