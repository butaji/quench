// The length-word and mark-bit encodings that the native records and the stencils share. ONE
// definition: the runtime's `heap::array_elements` and `heap::thin_slice` re-export these, and the
// stencil crate mounts this file (`stencils/layout.rs`) through `staged/layout_offsets.rs`. Plain
// constants only, so the file compiles in both builds.
#![allow(dead_code)]

/// The conservative `others` marker native code stores for uncounted writes.
pub const OTHERS_UNKNOWN: u32 = u32::MAX;
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The length word's flag that marks a narrow run of values.
pub(crate) const NARROW_LEN: u32 = 1 << 31;
/// The length word's flag that marks a run of doubles.
pub const DOUBLE_LEN: u32 = 1 << 30;
/// Both length flags: an encoded run.
pub const ENCODED_LEN: u32 = NARROW_LEN | DOUBLE_LEN;
/// Shift of the bit in `ArrayHeaderHead::len` marking 1-based dense indexing (`Origin`).
const ORIGIN_ONE_SHIFT: u32 = 29;
/// The length word's flag marking a 1-based dense array (`index - 1` maps to backing slot 0).
const ORIGIN_ONE_LEN: u32 = 1 << ORIGIN_ONE_SHIFT;
/// All metadata flags kept in `ArrayHeaderHead::len`.
pub const LEN_FLAGS_MASK: u32 = ENCODED_LEN | ORIGIN_ONE_LEN;

/// Which index a dense array's first element has. `Zero`: index `i` is backing slot `i`. `One`:
/// index `i` is slot `i - 1`. One fact, stored in two physical words: a backed array's header
/// length (`ORIGIN_ONE_LEN`) and an inline array's auxiliary word (`DENSE_ORIGIN_ONE`). Only these
/// methods read or write the bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Zero,
    One,
}

/// Auxiliary bit marking a 1-based inline array (`OBJECT_ARRAY | OBJECT_INLINE_STORAGE`).
const DENSE_ORIGIN_ONE_SHIFT: u32 = 26;
const DENSE_ORIGIN_ONE: u32 = 1 << DENSE_ORIGIN_ONE_SHIFT;

impl Origin {
    /// The origin a backed array's header length word (`ArrayHeaderHead::len`) records.
    pub const fn of_header(len: u32) -> Origin {
        if len & ORIGIN_ONE_LEN == 0 { Origin::Zero } else { Origin::One }
    }

    /// The origin an inline array's auxiliary word records.
    pub const fn of_aux(aux: u32) -> Origin {
        if aux & DENSE_ORIGIN_ONE == 0 { Origin::Zero } else { Origin::One }
    }

    /// This origin's bit in a header length word: `0` for `Zero`.
    pub const fn header_bits(self) -> u32 {
        match self {
            Origin::Zero => 0,
            Origin::One => ORIGIN_ONE_LEN,
        }
    }

    /// This origin's bit in an auxiliary word: `0` for `Zero`. As a mask, `!Origin::One.aux_bits()`
    /// clears it.
    pub const fn aux_bits(self) -> u32 {
        match self {
            Origin::Zero => 0,
            Origin::One => DENSE_ORIGIN_ONE,
        }
    }

    /// The index of the first element: `0` or `1`.
    pub const fn base(self) -> usize {
        match self {
            Origin::Zero => 0,
            Origin::One => 1,
        }
    }

    /// The shift that brings a header length word's origin bit to bit 0, for staged code that reads
    /// it as a word: `(len >> Origin::header_shift()) & 1` is `base()`.
    pub const fn header_shift() -> u32 {
        ORIGIN_ONE_SHIFT
    }

    /// The shift that brings an auxiliary word's origin bit to bit 0 (see `header_shift`).
    pub const fn aux_shift() -> u32 {
        DENSE_ORIGIN_ONE_SHIFT
    }
}
/// A slice header's top bit: the mark its owner may set on a non-empty slice.
pub(crate) const MARK_BIT: usize = 1 << (usize::BITS - 1);
