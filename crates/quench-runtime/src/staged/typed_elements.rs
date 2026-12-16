//! A typed array's element access as staged rows: the element at an in-bounds index of a view
//! proved once (`TypedView`, `typed_view`), read as a Number and written from one. The kind the
//! view's proof carries picks the element's width and conversion: a kind the proof compared with
//! the site's observed one (`ViewKind::Static`) is a constant, so an access keeps one arm; the
//! record's kind word (`ViewKind::Dynamic`) is tried against the kinds in turn. The conversions
//! are the language's: ToNumber of the loaded bits, ToInt32 modulo the width, the binary32
//! rounding and the clamped byte.

use super::region::Region;
use super::{NumericStage, Stage};
use crate::heap::TypedArrayKind;
use crate::typed_ir::{IntRange, Type};

/// Bytes in the eight-byte word a field of at most eight bytes is read through.
const TYPED_FIELD_WORD_BYTES: usize = 8;
/// Bytes in a binary16 element.
const TYPED_FLOAT16_BYTES: usize = 2;
/// Bytes in a binary32 element.
const TYPED_FLOAT32_BYTES: usize = 4;
/// Bytes in a binary64 element.
const TYPED_FLOAT64_BYTES: usize = 8;

/// A typed array's elements as an access reads them, once proved: the first element's address
/// and the element count (below 2^31, so an int32 index below zero is no index), in one width,
/// and the kind.
#[derive(Clone, Copy)]
pub struct TypedView<W> {
    pub values: W,
    pub length: W,
    pub kind: ViewKind<W>,
    /// Whether the access's index is proved below `length` (a range proof, or its loop's entry
    /// comparing its bound with the length once: `lane_region::loop_versions`), so no test of it
    /// remains.
    pub within: bool,
}

/// The kind of a proved view: the kind the proof compared the record's with, or the record's
/// `TypedArrayKind` discriminant, which an access dispatches on.
#[derive(Clone, Copy, Debug)]
pub enum ViewKind<W> {
    #[cfg(not(stencil_build))]
    Bits(Bits),
    Static(NativeKind),
    Dynamic(W),
}

#[cfg(not(stencil_build))]
impl<W> ViewKind<W> {
    pub(in crate::staged) fn map<U>(self, f: impl FnOnce(W) -> U) -> ViewKind<U> {
        match self {
            Self::Bits(bits) => ViewKind::Bits(bits),
            Self::Static(native) => ViewKind::Static(native),
            Self::Dynamic(word) => ViewKind::Dynamic(f(word)),
        }
    }
}

/// A kind whose elements native code reads and writes in place, with what its element is.
#[derive(Clone, Copy, Debug)]
pub struct NativeKind {
    pub kind: TypedArrayKind,
    element: Element,
}

impl NativeKind {
    /// `kind` as a native kind; `None` for Float16 and the BigInt kinds, which stay on the general path.
    #[inline]
    pub fn new(kind: TypedArrayKind) -> Option<Self> {
        native_kind_index(kind).map(native_kind_at)
    }

    /// The type of an element read of this kind: an integer element's range (an int32 type for
    /// the kinds of at most 32 bits, a signed one's or an unsigned one's), a float element's Number.
    pub fn element_type(self) -> Type {
        match self.element {
            Element::Integer(integer) => Type::int(integer.range(self.kind.width())),
            Element::Float32 | Element::Float64 => Type::NUMBER,
        }
    }

    /// Whether this kind stores an int32 by its low bytes (ToInt32 modulo its width, which is the int32's
    /// own bits): every integer kind but the clamped byte (`typed_write_int`).
    #[inline]
    pub const fn wraps_int32(self) -> bool {
        matches!(self.element, Element::Integer(integer) if !matches!(integer, Integer::Clamped8))
    }

    /// Whether every element of this kind is an int32 (`typed_read_integer` reads it as one): every integer kind but Uint32.
    #[inline]
    pub const fn is_int32(self) -> bool {
        matches!(self.element, Element::Integer(integer) if !matches!(integer, Integer::Unsigned32))
    }
}

/// The integer elements, by the load that makes their int32 word and the store of its low bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Integer {
    Unsigned8,
    Clamped8,
    Signed8,
    Unsigned16,
    Signed16,
    Signed32,
    Unsigned32,
}

impl Integer {
    fn signed(self) -> bool {
        matches!(self, Self::Signed8 | Self::Signed16 | Self::Signed32)
    }

    /// The range of an element of `width` bytes.
    fn range(self, width: usize) -> IntRange {
        let bits = width as u32 * u8::BITS;
        if self.signed() {
            let half = 1_i64 << (bits - 1);
            IntRange {
                min: -half,
                max: half - 1,
            }
        } else {
            IntRange {
                min: 0,
                max: (1_i64 << bits) - 1,
            }
        }
    }
}

/// What a kind's element is: an integer, or a binary32 or binary64 float.
#[derive(Clone, Copy, Debug)]
enum Element {
    Integer(Integer),
    Float32,
    Float64,
}

/// One catalog for staged kind dispatch and for specializing a whole run at
/// entry. Each arm passes a constant so its element conversion folds away.
macro_rules! native_elements {
    ($($kind:ident => $element:expr),+ $(,)?) => {
        const ELEMENTS: &[NativeKind] = &[
            $(NativeKind { kind: TypedArrayKind::$kind, element: $element }),+
        ];
        pub const NATIVE_KINDS: usize = ELEMENTS.len();

        #[cfg(not(stencil_build))]
        impl NativeKind {
            #[inline]
            fn specialize<R>(self, project: impl FnOnce(Self) -> R) -> R {
                match self.kind {
                    $(TypedArrayKind::$kind => project(Self {
                        kind: TypedArrayKind::$kind, element: $element,
                    }),)+
                    _ => unreachable!("only native kinds have a staged element"),
                }
            }
        }
    };
}

native_elements! {
    Float64 => Element::Float64,
    Int32 => Element::Integer(Integer::Signed32),
    Uint8 => Element::Integer(Integer::Unsigned8),
    Float32 => Element::Float32,
    Uint32 => Element::Integer(Integer::Unsigned32),
    Int16 => Element::Integer(Integer::Signed16),
    Uint16 => Element::Integer(Integer::Unsigned16),
    Int8 => Element::Integer(Integer::Signed8),
    Uint8Clamped => Element::Integer(Integer::Clamped8),
}

/// The position of each kind among `ELEMENTS`, by the kind's discriminant; `None` for the kinds
/// without a native element.
const NATIVE_INDEX_OF_KIND: [Option<u32>; TypedArrayKind::COUNT] = native_index_table();

/// `NATIVE_INDEX_OF_KIND`, derived from `ELEMENTS` at compile time.
const fn native_index_table() -> [Option<u32>; TypedArrayKind::COUNT] {
    let mut table = [None; TypedArrayKind::COUNT];
    let mut index = 0;
    while index < NATIVE_KINDS {
        table[ELEMENTS[index].kind as usize] = Some(index as u32);
        index += 1;
    }
    table
}

/// The position of `kind` among the native kinds: the index a typed element record keeps in its
/// immediate, which `native_kind_at` reads back (`None` for Float16 and the BigInt kinds).
#[inline]
pub fn native_kind_index(kind: TypedArrayKind) -> Option<u32> {
    NATIVE_INDEX_OF_KIND[kind as usize]
}

/// The native kind at `index` (`native_kind_index`).
#[inline]
pub const fn native_kind_at(index: u32) -> NativeKind {
    ELEMENTS[index as usize]
}

/// The int32 word of the `integer` element at `address`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn load_integer<S: Stage>(stage: &mut S, integer: Integer, address: S::Word) -> S::Word {
    match integer {
        Integer::Unsigned8 | Integer::Clamped8 => {
            stage.load_u8(Region::Elements.mutable(), address, 0)
        }
        Integer::Signed8 => stage.load_i8(Region::Elements.mutable(), address, 0),
        Integer::Unsigned16 => stage.load_u16(Region::Elements.mutable(), address, 0),
        Integer::Signed16 => stage.load_i16(Region::Elements.mutable(), address, 0),
        Integer::Signed32 => stage.load_i32(Region::Elements.mutable(), address, 0),
        Integer::Unsigned32 => stage.load_u32(Region::Elements.mutable(), address, 0),
    }
}

/// The Number (an `f64` word) of the `element` at `address`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn load_number<S: NumericStage>(stage: &mut S, element: Element, address: S::Word) -> S::Word {
    match element {
        Element::Float64 => stage.load_f64(Region::Elements.mutable(), address, 0),
        Element::Float32 => {
            let single = stage.load_f32(Region::Elements.mutable(), address, 0);
            stage.f32_to_f64(single)
        }
        Element::Integer(integer) => {
            let word = load_integer(stage, integer, address);
            if integer == Integer::Unsigned32 {
                stage.u32_to_f64(word)
            } else {
                stage.i32_to_f64(word)
            }
        }
    }
}

/// Stores the low bytes of the int32 word `word` as the `integer` element at `address`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn store_integer<S: Stage>(stage: &mut S, integer: Integer, address: S::Word, word: S::Word) {
    match integer {
        Integer::Unsigned8 | Integer::Clamped8 | Integer::Signed8 => {
            stage.store_u8(Region::Elements.mutable(), address, 0, word)
        }
        Integer::Unsigned16 | Integer::Signed16 => {
            stage.store_u16(Region::Elements.mutable(), address, 0, word)
        }
        Integer::Signed32 | Integer::Unsigned32 => {
            let word = stage.uextend32(word);
            stage.store_u32(Region::Elements.mutable(), address, 0, word);
        }
    }
}

/// Stores the Number `number` as the `element` at `address`: a float as it is (binary32
/// rounded), a clamped byte by its clamp, any other integer by ToInt32 modulo its width; a
/// ToInt32 the stage cannot make leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn store_number<S: NumericStage>(
    stage: &mut S,
    element: Element,
    address: S::Word,
    number: S::Word,
    miss: S::Miss,
) -> Option<()> {
    match element {
        Element::Float64 => stage.store_f64(Region::Elements.mutable(), address, 0, number),
        Element::Float32 => {
            let single = stage.f64_to_f32(number);
            stage.store_f32(Region::Elements.mutable(), address, 0, single);
        }
        Element::Integer(integer) => {
            let word = match integer {
                Integer::Clamped8 => stage.clamp_u8(number),
                _ => stage.to_int32(number, miss)?,
            };
            store_integer(stage, integer, address, word);
        }
    }
    Some(())
}

#[cfg(not(stencil_build))]
#[path = "typed_elements/bits.rs"]
mod bits;
#[cfg(not(stencil_build))]
pub use bits::Bits;

#[path = "typed_elements/access.rs"]
mod access;
pub use access::typed_read_integer;
pub(crate) use access::{typed_read, typed_read_value, typed_write, typed_write_int};

#[cfg(not(stencil_build))]
#[path = "typed_elements/bytes.rs"]
mod bytes;
#[cfg(not(stencil_build))]
pub use bytes::*;

/// The element searches of the runtime's own typed arrays (`find_number_element`): not part of the
/// stencil build, which has no Concrete stage.
#[cfg(not(stencil_build))]
mod runtime {
    use super::super::math::half_to_f64;
    use super::*;

    /// The index of the first element of `elements` (the bytes of a run of `kind` elements, in native
    /// order) at or after `from` whose Number matches `search`: strict equality, or under
    /// `nan_matches` (SameValueZero) a NaN matching a NaN; zeros of either sign are equal.
    ///
    /// The search value is converted to the kind once, outside the scan, and a value the kind cannot
    /// hold exactly matches nothing. The scan is one loop per kind over fixed-width fields read with
    /// `from_ne_bytes`, with no per-element conversion and no copy of the bytes.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn find_number_element(
        elements: &[u8],
        kind: TypedArrayKind,
        from: usize,
        search: f64,
        nan_matches: bool,
    ) -> Option<usize> {
        let rest = fields_from(elements, kind, from)?;
        scan_kind(rest, kind, search, nan_matches).map(|index| index + from)
    }

    /// The bytes of `elements` from element `from` of `kind` on; `None` past its end.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn fields_from(elements: &[u8], kind: TypedArrayKind, from: usize) -> Option<&[u8]> {
        elements.get(from.checked_mul(kind.width())?..)
    }

    /// The index, within `rest` (whole fields of `kind`), of the first element matching `search`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn scan_kind(
        rest: &[u8],
        kind: TypedArrayKind,
        search: f64,
        nan_matches: bool,
    ) -> Option<usize> {
        match kind {
            TypedArrayKind::Float64 => {
                find_float::<TYPED_FLOAT64_BYTES>(rest, search, nan_matches, f64::from_ne_bytes)
            }
            TypedArrayKind::Float32 => find_binary32(rest, search, nan_matches),
            TypedArrayKind::Float16 => {
                find_float::<TYPED_FLOAT16_BYTES>(rest, search, nan_matches, |field| {
                    half_to_f64(u16::from_ne_bytes(field))
                })
            }
            TypedArrayKind::Int8 => find_integer(rest, search, i8::from_ne_bytes),
            TypedArrayKind::Uint8 | TypedArrayKind::Uint8Clamped => {
                find_integer(rest, search, u8::from_ne_bytes)
            }
            TypedArrayKind::Int16 => find_integer(rest, search, i16::from_ne_bytes),
            TypedArrayKind::Uint16 => find_integer(rest, search, u16::from_ne_bytes),
            TypedArrayKind::Int32 => find_integer(rest, search, i32::from_ne_bytes),
            TypedArrayKind::Uint32 => find_integer(rest, search, u32::from_ne_bytes),
            TypedArrayKind::BigInt64 | TypedArrayKind::BigUint64 => None,
        }
    }

    /// `scan_kind` for binary32 elements: a Number no binary32 holds exactly matches no element.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn find_binary32(rest: &[u8], search: f64, nan_matches: bool) -> Option<usize> {
        if !search.is_nan() && f64::from(search as f32) != search {
            return None;
        }
        find_float::<TYPED_FLOAT32_BYTES>(rest, search, nan_matches, |field| {
            f64::from(f32::from_ne_bytes(field))
        })
    }

    /// The index, within `rest` (whole fields of `W` bytes), of the first field whose `matches` holds.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn scan_fields<const W: usize>(
        rest: &[u8],
        matches: impl Fn([u8; W]) -> bool,
    ) -> Option<usize> {
        rest.as_chunks::<W>()
            .0
            .iter()
            .position(|field| matches(*field))
    }

    /// `find_number_element` for a float kind of `W`-byte fields, decoded to a Number by `decode`. A NaN
    /// search matches only a NaN element, and only under SameValueZero; zeros of either sign compare equal.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn find_float<const W: usize>(
        rest: &[u8],
        search: f64,
        nan_matches: bool,
        decode: fn([u8; W]) -> f64,
    ) -> Option<usize> {
        if search.is_nan() {
            return if nan_matches {
                scan_fields::<W>(rest, |field| decode(field).is_nan())
            } else {
                None
            };
        }
        scan_fields::<W>(rest, |field| decode(field) == search)
    }

    /// `find_number_element` for an integer kind of `W`-byte fields, read by `decode`. The search is
    /// converted once: a NaN, an infinity, a fraction or a value outside the kind matches nothing.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn find_integer<T: TryFrom<i64> + PartialEq, const W: usize>(
        rest: &[u8],
        search: f64,
        decode: fn([u8; W]) -> T,
    ) -> Option<usize> {
        if search.fract() != 0.0 {
            return None;
        }
        let target = T::try_from(search as i64).ok()?;
        scan_fields::<W>(rest, |field| decode(field) == target)
    }
}
#[cfg(not(stencil_build))]
pub(crate) use runtime::*;
