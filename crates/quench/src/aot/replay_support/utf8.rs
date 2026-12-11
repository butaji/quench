//! UTF-8 bytes to UTF-16 code units by the Encoding Standard's decoder, which Node's
//! StringDecoder follows: one U+FFFD per maximal invalid subpart, and a sequence a chunk's end
//! cuts held in the state until the next chunk completes it or the input ends. It runs in the
//! residual support object, which links no `core` code that does not inline: no panics, no
//! out-of-line calls.

const REPLACEMENT: u16 = char::REPLACEMENT_CHARACTER as u16;
/// A continuation byte's bounds, its payload bits and their count.
/// The top two bits of a UTF-8 byte, and their value in a byte that continues a character (`10xxxxxx`).
pub(super) const CONTINUATION_MASK: u8 = 0xC0;
pub(super) const CONTINUATION_TAG: u8 = 0x80;
const CONTINUATION_LOWER: u8 = CONTINUATION_TAG;
const CONTINUATION_UPPER: u8 = CONTINUATION_TAG | CONTINUATION_BITS;
const CONTINUATION_BITS: u8 = !CONTINUATION_MASK;
pub(super) const CONTINUATION_SHIFT: u32 = 6;
/// The first code point past the Basic Multilingual Plane, and a surrogate pair's halves.
pub(super) const SUPPLEMENTARY: u32 = 0x1_0000;
const HIGH_SURROGATE: u32 = 0xD800;
const LOW_SURROGATE: u32 = 0xDC00;
const SURROGATE_BITS: u32 = 10;
const SURROGATE_MASK: u32 = (1 << SURROGATE_BITS) - 1;
/// The units of a surrogate pair.
const PAIR_UNITS: usize = 2;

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
        let (mut read, mut written) = (0, 0);
        while read < bytes.len() {
            if self.needed == 0 {
                // SAFETY: bytes `read..` are the slice's; the caller's room holds a unit per byte.
                let run = unsafe {
                    widen_ascii(
                        bytes.as_ptr().add(read),
                        bytes.len() - read,
                        out.add(written),
                    )
                };
                (read, written) = (read + run, written + run);
            }
            if let Some(&byte) = bytes.get(read) {
                // SAFETY: the caller's room, as above.
                written += unsafe { self.step(byte, out.add(written)) };
                read += 1;
            }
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

    /// Starts the sequence `byte` leads (`LEADS`); false where `byte` leads none.
    fn lead(&mut self, byte: u8) -> bool {
        let Some(lead) = LEADS
            .iter()
            .find(|lead| (lead.first..=lead.last).contains(&byte))
        else {
            return false;
        };
        *self = Self {
            needed: lead.needed,
            point: u32::from(byte & lead.bits),
            lower: lead.lower,
            upper: lead.upper,
        };
        true
    }
}

/// The lead bytes `first..=last` of a sequence: the continuation bytes it needs, the bits of the
/// lead its code point keeps, and the bounds of its second byte (no overlong form, surrogate or
/// point past U+10FFFF).
struct Lead {
    first: u8,
    last: u8,
    needed: u8,
    bits: u8,
    lower: u8,
    upper: u8,
}

/// The Encoding Standard's UTF-8 lead bytes.
const LEADS: [Lead; 8] = [
    Lead {
        first: 0xC2,
        last: 0xDF,
        needed: 1,
        bits: 0x1F,
        lower: CONTINUATION_LOWER,
        upper: CONTINUATION_UPPER,
    },
    Lead {
        first: 0xE0,
        last: 0xE0,
        needed: 2,
        bits: 0x0F,
        lower: 0xA0,
        upper: CONTINUATION_UPPER,
    },
    Lead {
        first: 0xE1,
        last: 0xEC,
        needed: 2,
        bits: 0x0F,
        lower: CONTINUATION_LOWER,
        upper: CONTINUATION_UPPER,
    },
    Lead {
        first: 0xED,
        last: 0xED,
        needed: 2,
        bits: 0x0F,
        lower: CONTINUATION_LOWER,
        upper: 0x9F,
    },
    Lead {
        first: 0xEE,
        last: 0xEF,
        needed: 2,
        bits: 0x0F,
        lower: CONTINUATION_LOWER,
        upper: CONTINUATION_UPPER,
    },
    Lead {
        first: 0xF0,
        last: 0xF0,
        needed: 3,
        bits: 0x07,
        lower: 0x90,
        upper: CONTINUATION_UPPER,
    },
    Lead {
        first: 0xF1,
        last: 0xF3,
        needed: 3,
        bits: 0x07,
        lower: CONTINUATION_LOWER,
        upper: CONTINUATION_UPPER,
    },
    Lead {
        first: 0xF4,
        last: 0xF4,
        needed: 3,
        bits: 0x07,
        lower: CONTINUATION_LOWER,
        upper: 0x8F,
    },
];

/// The bytes of a word the ASCII run tests at once, and the bit that marks a byte not ASCII.
const WORD_BYTES: usize = core::mem::size_of::<u64>();
const HIGH_BITS: u64 = u64::from_ne_bytes([CONTINUATION_LOWER; WORD_BYTES]);
/// The masks that spread a word's four low bytes into four 16-bit lanes.
const LANES_16: u64 = 0x0000_FFFF_0000_FFFF;
const LANES_8: u64 = 0x00FF_00FF_00FF_00FF;

/// Widens the ASCII bytes that `length` bytes from `from` begin with into units from `out`, a
/// word at a time, and returns their count.
///
/// # Safety
/// `from` holds `length` bytes, and `out` room for as many units.
unsafe fn widen_ascii(from: *const u8, length: usize, out: *mut u16) -> usize {
    let mut at = 0;
    while at + WORD_BYTES <= length {
        // SAFETY: a whole word lies inside the bytes.
        let word = u64::from_le(unsafe { from.add(at).cast::<u64>().read_unaligned() });
        let high = word & HIGH_BITS;
        if high != 0 {
            let run = (high.trailing_zeros() / u8::BITS) as usize;
            // SAFETY: the run's bytes are inside the word, and the room is the caller's.
            return at + unsafe { widen_bytes(from.add(at), run, out.add(at)) };
        }
        // SAFETY: the room holds the word's eight units.
        unsafe {
            let units = out.add(at).cast::<u64>();
            units.write_unaligned(spread(word).to_le());
            units
                .add(1)
                .write_unaligned(spread(word >> u32::BITS).to_le());
        }
        at += WORD_BYTES;
    }
    // SAFETY: the bytes past the last whole word, and the caller's room.
    at + unsafe { widen_bytes(from.add(at), length - at, out.add(at)) }
}

/// The four low bytes of `word` as four 16-bit lanes, low byte first.
fn spread(word: u64) -> u64 {
    let half = word & u64::from(u32::MAX);
    let lanes = (half | (half << u16::BITS)) & LANES_16;
    (lanes | (lanes << u8::BITS)) & LANES_8
}

/// Widens the ASCII bytes the `length` bytes from `from` begin with, a byte at a time.
///
/// # Safety
/// As `widen_ascii`.
unsafe fn widen_bytes(from: *const u8, length: usize, out: *mut u16) -> usize {
    for at in 0..length {
        // SAFETY: the caller's bounds.
        let byte = unsafe { *from.add(at) };
        if byte >= CONTINUATION_LOWER {
            return at;
        }
        // SAFETY: the caller's room.
        unsafe { *out.add(at) = u16::from(byte) };
    }
    length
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
    PAIR_UNITS
}
