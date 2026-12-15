//! A DataView's fixed-width element access as staged rows: the bytes at an in-bounds offset of a
//! view proved once (`DataViewWords`, `prove_data_view`), read as a Number and written from one.
//! A view's record is published with the kind `NO_KIND` (a view that is no typed array), its data
//! the first byte of the view and its length the view's byte length, so the proof is the typed
//! array's record loads with the kind the DataView publishes. The endianness is a condition the
//! caller computes: a big-endian integer is its bytes swapped, a big-endian float leaves at the
//! miss (no bit cast is on the stage), and an offset the view cannot hold leaves too, so the VM
//! raises what the call must. The conversions are the language's: ToNumber of the loaded bits,
//! ToInt32 modulo the width for a store, the binary32 rounding of a float store.

use super::region::Region;
use super::typed_view::{TypedRecords, kind_view};
use super::{NumericStage, Stage};
use crate::heap::NO_KIND;

/// Bytes in a 16-bit element.
const HALF_WORD_BYTES: usize = size_of::<u16>();
/// Bytes in a 32-bit element.
const WORD_BYTES: usize = size_of::<u32>();
/// Bytes in a 64-bit element.
const DOUBLE_WORD_BYTES: usize = size_of::<u64>();
/// Bits in an int32 word.
const INT32_BITS: u32 = 32;
/// The largest index an int32 word can hold non-negative: a negative int32 is a larger unsigned word.
const INDEX_LIMIT: u64 = 0x7fff_ffff;
/// One byte of a word.
const BYTE_MASK: u64 = 0xff;
/// The low 16 bits of a word.
const HALF_WORD_MASK: u64 = 0xffff;
/// The low 32 bits of a word.
const WORD_MASK: u64 = 0xffff_ffff;
/// The second byte of a 32-bit word, in place.
const SECOND_BYTE_MASK: u64 = 0xff00;
/// The third byte of a 32-bit word, in place.
const THIRD_BYTE_MASK: u64 = 0xff_0000;
/// The shift that brings a 32-bit word's top byte down.
const TOP_BYTE_SHIFT: u32 = 24;

/// The fixed-width element kinds a DataView reads and writes in place (Float16 and BigInt stay on the general path).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DataViewElement {
    Int8,
    Uint8,
    Int16,
    Uint16,
    Int32,
    Uint32,
    Float32,
    Float64,
}

impl DataViewElement {
    /// The element's width in bytes.
    pub(crate) const fn width(self) -> usize {
        match self {
            Self::Int8 | Self::Uint8 => 1,
            Self::Int16 | Self::Uint16 => HALF_WORD_BYTES,
            Self::Int32 | Self::Uint32 | Self::Float32 => WORD_BYTES,
            Self::Float64 => DOUBLE_WORD_BYTES,
        }
    }

    /// Whether the element is a binary32 or binary64 float.
    pub(crate) const fn is_float(self) -> bool {
        matches!(self, Self::Float32 | Self::Float64)
    }
}

/// A DataView's bytes as an access reads them, once proved: the address of its first byte and its byte length (below 2^31).
#[derive(Clone, Copy)]
pub struct DataViewWords<W> {
    pub values: W,
    pub length: W,
}

/// The view of the DataView `base`, proved for an access (`writable` to store): `None` (leaving at `miss`) for any other
/// value, a record that is no DataView (its kind is not `NO_KIND`), a stale or detached record, or (to store) bytes another
/// buffer shares.
#[inline(always)]
pub fn prove_data_view<S: Stage>(
    stage: &mut S,
    records: TypedRecords<S::Word>,
    base: S::Word,
    writable: bool,
    miss: S::Miss,
) -> Option<DataViewWords<S::Word>> {
    let (values, length) = kind_view(stage, records, base, NO_KIND, writable, miss)?;
    Some(DataViewWords { values, length })
}

/// The address of the element at `index` (an int32 word) of `view`, leaving at `miss` where the index is negative or the
/// element of `width` bytes does not lie inside the view.
#[inline(always)]
fn element_address<S: Stage>(
    stage: &mut S,
    view: DataViewWords<S::Word>,
    index: S::Word,
    width: usize,
    miss: S::Miss,
) -> Option<S::Word> {
    // A negative int32 is a huge unsigned word, so one test keeps the index non-negative and below 2^31.
    let negative = stage.ugt_imm(index, INDEX_LIMIT);
    let in_range = stage.not(negative);
    stage.guard(in_range, miss)?;
    // `index + width <= length`, as `index + width < length + 1` with no wrap.
    let end = stage.add_imm(index, width as u64);
    let room = stage.add_imm(view.length, 1u64);
    let fits = stage.ult(end, room);
    stage.guard(fits, miss)?;
    Some(stage.add(view.values, index))
}

/// The unsigned word of the `width`-byte integer at `address`, in its stored byte order.
#[inline(always)]
fn load_unsigned<S: Stage>(stage: &mut S, address: S::Word, width: usize) -> S::Word {
    match width {
        1 => stage.load_u8(Region::Elements.mutable(), address, 0),
        HALF_WORD_BYTES => stage.load_u16(Region::Elements.mutable(), address, 0),
        _ => stage.load_u32(Region::Elements.mutable(), address, 0),
    }
}

/// `word`'s low `width` bytes reversed (a 2- or 4-byte word; a byte is its own order), by shifts and masks.
#[inline(always)]
fn swap_bytes<S: Stage>(stage: &mut S, word: S::Word, width: usize) -> S::Word {
    match width {
        HALF_WORD_BYTES => {
            let low = stage.and_imm(word, BYTE_MASK);
            let up = stage.mul_imm(low, 1u64 << u8::BITS);
            let high = stage.shr_imm(word, u8::BITS);
            stage.or(up, high)
        }
        WORD_BYTES => {
            let byte0 = stage.and_imm(word, BYTE_MASK);
            let byte1 = stage.and_imm(word, SECOND_BYTE_MASK);
            let byte2 = stage.and_imm(word, THIRD_BYTE_MASK);
            let byte3 = stage.shr_imm(word, TOP_BYTE_SHIFT);
            let a = stage.mul_imm(byte0, 1u64 << TOP_BYTE_SHIFT);
            let b = stage.mul_imm(byte1, 1u64 << u8::BITS);
            let c = stage.shr_imm(byte2, u8::BITS);
            let ab = stage.or(a, b);
            let cd = stage.or(c, byte3);
            stage.or(ab, cd)
        }
        _ => word,
    }
}

/// The int32 word of `unsigned`, a `width`-byte value zero-extended, sign-extended from its top bit where the element is signed.
#[inline(always)]
fn sign_extend<S: Stage>(stage: &mut S, unsigned: S::Word, width: usize) -> S::Word {
    let shift = INT32_BITS - u8::BITS * width as u32;
    let up = stage.mul_imm(unsigned, 1u64 << shift);
    stage.sar32_imm(up, shift)
}

/// The Number at byte offset `index` of `view` for `element`, the bytes read in the order `little` names. A big-endian
/// float leaves at `miss`; an offset the element does not fit inside leaves too.
#[inline(always)]
pub fn data_view_read<S: NumericStage>(
    stage: &mut S,
    view: DataViewWords<S::Word>,
    index: S::Word,
    element: DataViewElement,
    little: S::Cond,
    miss: S::Miss,
) -> Option<S::Word> {
    if element.is_float() {
        stage.guard(little, miss)?;
    }
    let address = element_address(stage, view, index, element.width(), miss)?;
    match element {
        DataViewElement::Float64 => Some(stage.load_f64(Region::Elements.mutable(), address, 0)),
        DataViewElement::Float32 => {
            let single = stage.load_f32(Region::Elements.mutable(), address, 0);
            Some(stage.f32_to_f64(single))
        }
        DataViewElement::Int8 { .. } |
        DataViewElement::Uint8 { .. } |
        DataViewElement::Int16 { .. } |
        DataViewElement::Uint16 { .. } |
        DataViewElement::Int32 { .. } |
        DataViewElement::Uint32 { .. } => Some(read_integer(stage, address, element, little)),
    }
}

/// The Number of the integer `element` at `address`, its bytes in the order `little` names.
#[inline(always)]
fn read_integer<S: NumericStage>(
    stage: &mut S,
    address: S::Word,
    element: DataViewElement,
    little: S::Cond,
) -> S::Word {
    let width = element.width();
    let raw = load_unsigned(stage, address, width);
    let word = if width == 1 {
        raw
    } else {
        let swapped = swap_bytes(stage, raw, width);
        stage.select(little, raw, swapped)
    };
    let int = match element {
        DataViewElement::Int8 | DataViewElement::Int16 => sign_extend(stage, word, width),
        DataViewElement::Uint8 { .. } |
        DataViewElement::Uint16 { .. } |
        DataViewElement::Int32 { .. } |
        DataViewElement::Uint32 { .. } |
        DataViewElement::Float32 { .. } |
        DataViewElement::Float64 { .. } => word,
    };
    match element {
        DataViewElement::Uint32 => stage.u32_to_f64(int),
        DataViewElement::Int8 { .. } |
        DataViewElement::Uint8 { .. } |
        DataViewElement::Int16 { .. } |
        DataViewElement::Uint16 { .. } |
        DataViewElement::Int32 { .. } |
        DataViewElement::Float32 { .. } |
        DataViewElement::Float64 { .. } => stage.i32_to_f64(int),
    }
}

/// Stores the Number `number` at byte offset `index` of `view` as `element`, the bytes written in the order `little` names.
/// A big-endian float, an offset the element does not fit inside, or a ToInt32 the stage cannot make leaves at `miss`, before
/// any byte is written.
#[inline(always)]
pub fn data_view_write<S: NumericStage>(
    stage: &mut S,
    view: DataViewWords<S::Word>,
    index: S::Word,
    element: DataViewElement,
    little: S::Cond,
    number: S::Word,
    miss: S::Miss,
) -> Option<()> {
    if element.is_float() {
        stage.guard(little, miss)?;
    }
    let width = element.width();
    let address = element_address(stage, view, index, width, miss)?;
    match element {
        DataViewElement::Float64 => stage.store_f64(Region::Elements.mutable(), address, 0, number),
        DataViewElement::Float32 => {
            let single = stage.f64_to_f32(number);
            stage.store_f32(Region::Elements.mutable(), address, 0, single);
        }
        DataViewElement::Int8 { .. } |
        DataViewElement::Uint8 { .. } |
        DataViewElement::Int16 { .. } |
        DataViewElement::Uint16 { .. } |
        DataViewElement::Int32 { .. } |
        DataViewElement::Uint32 { .. } => write_integer(stage, address, width, little, number, miss)?,
    }
    Some(())
}

/// Stores the ToInt32 of `number` as the `width`-byte integer at `address`, its bytes in the order `little` names.
#[inline(always)]
fn write_integer<S: NumericStage>(
    stage: &mut S,
    address: S::Word,
    width: usize,
    little: S::Cond,
    number: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let word = stage.to_int32(number, miss)?;
    let low = match width {
        1 => stage.and_imm(word, BYTE_MASK),
        HALF_WORD_BYTES => stage.and_imm(word, HALF_WORD_MASK),
        _ => stage.and_imm(word, WORD_MASK),
    };
    let stored = if width == 1 {
        low
    } else {
        let swapped = swap_bytes(stage, low, width);
        stage.select(little, low, swapped)
    };
    match width {
        1 => stage.store_u8(Region::Elements.mutable(), address, 0, stored),
        HALF_WORD_BYTES => stage.store_u16(Region::Elements.mutable(), address, 0, stored),
        _ => {
            let stored = stage.uextend32(stored);
            stage.store_u32(Region::Elements.mutable(), address, 0, stored);
        }
    }
    Some(())
}
