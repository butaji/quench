//! The runtime's own element conversions over bytes (byte order, Float16, the Concrete instantiation
//! of the element rows): not part of the stencil build, which has no Concrete stage.
use super::super::Concrete;
use super::super::math::{f64_to_half, half_to_f64};
use super::*;
use crate::Value;

/// The byte order of the host, which a typed array's elements are read and written in.
pub const NATIVE_LITTLE_ENDIAN: bool = cfg!(target_endian = "little");

impl NativeKind {
    /// A run specializes the same Number loads as a single element. Its caller
    /// proved the complete index range, including negative strides, at entry.
    ///
    /// # Safety
    /// Every selected element must lie inside the live backing at `base`.
    #[inline]
    pub unsafe fn load_run(self, base: *const u8, first: i64, step: i64, out: &mut [f64]) {
        self.specialize(|native| {
            let mut stage = Concrete::new(std::ptr::null());
            for (k, result) in out.iter_mut().enumerate() {
                let index = first + step * k as i64;
                let bits = access::read_element(&mut stage, base as u64, index as u64, native);
                *result = f64::from_bits(bits);
            }
        });
    }

    /// The kernel already has Number bits. Only the element conversion remains.
    ///
    /// # Safety
    /// Every selected element lies in the exclusively writable backing at `base`.
    #[inline]
    pub unsafe fn store_run(
        self,
        base: *mut u8,
        first: isize,
        step: isize,
        numbers: impl Iterator<Item = f64>,
    ) {
        self.specialize(|native| {
            let mut stage = Concrete::new(std::ptr::null());
            for (k, number) in numbers.enumerate() {
                let index = first + step * k as isize;
                let operands = (base as u64, index as u64, number.to_bits());
                let stored = access::write_element(&mut stage, operands, native, ());
                debug_assert!(stored.is_some(), "Concrete stores every Number");
            }
        });
    }
}

/// The bytes of `field` in native order, in an eight-byte word whose first `field.len()` bytes
/// they fill: `field` reversed where `little_endian` is not the host's order (the byte swap a
/// DataView field needs; the Stage rows have no swap).
#[inline(always)]
pub fn native_word(field: &[u8], little_endian: bool) -> [u8; TYPED_FIELD_WORD_BYTES] {
    let mut word = [0; TYPED_FIELD_WORD_BYTES];
    let width = field.len();
    if little_endian == NATIVE_LITTLE_ENDIAN {
        word[..width].copy_from_slice(field);
    } else {
        for (target, source) in word[..width].iter_mut().zip(field.iter().rev()) {
            *target = *source;
        }
    }
    word
}

/// The Number of the element of `kind` whose bytes are `field` (`kind.width()` of them, in
/// `little_endian` order): the element's load (`load_number`) over the field in native order, or
/// binary16 for Float16. Both the typed array reads and the DataView gets (`staged::typed_view`)
/// are this body. Panics for the BigInt kinds, which are no Number.
#[inline(always)]
pub fn element_number(kind: TypedArrayKind, field: &[u8], little_endian: bool) -> f64 {
    if little_endian == NATIVE_LITTLE_ENDIAN
        && let Some(NativeKind { element, .. }) = NativeKind::new(kind)
    {
        // Native bytes need no word: the load reads the field's `kind.width()` bytes in place.
        debug_assert_eq!(field.len(), kind.width());
        return f64::from_bits(load_number(
            &mut Concrete::new(std::ptr::null()),
            element,
            field.as_ptr() as u64,
        ));
    }
    let word = native_word(field, little_endian);
    match kind {
        TypedArrayKind::Float16 => half_to_f64(u16::from_ne_bytes([word[0], word[1]])),
        _ => {
            let element = NativeKind::new(kind)
                .expect("a BigInt element is no Number")
                .element;
            f64::from_bits(load_number(
                &mut Concrete::new(std::ptr::null()),
                element,
                word.as_ptr() as u64,
            ))
        }
    }
}

/// The int32 of the element of `kind` whose native bytes are `field`, for a kind whose every
/// element is an int32 (the integer kinds of at most 32 bits but Uint32); `None` otherwise. The
/// integer load (`load_integer`), with no Number made of it.
#[inline(always)]
pub(crate) fn element_integer(kind: TypedArrayKind, field: &[u8]) -> Option<i32> {
    match NativeKind::new(kind)?.element {
        Element::Integer(Integer::Unsigned32) | Element::Float32 | Element::Float64 => None,
        Element::Integer(integer) => {
            // Native bytes need no word: the load reads the field's `kind.width()` bytes in place.
            debug_assert_eq!(field.len(), kind.width());
            Some(load_integer(
                &mut Concrete::new(std::ptr::null()),
                integer,
                field.as_ptr() as u64,
            ) as u32 as i32)
        }
    }
}

/// The encoding of `number` as an element of `kind` (ToInt32 modulo the width, the clamped byte,
/// the binary32 or binary16 rounding), in native order in the first `kind.width()` bytes: the
/// element's store (`store_number`) into a word. Panics for the BigInt kinds, which take BigInts.
#[inline(always)]
pub(crate) fn element_word(kind: TypedArrayKind, number: f64) -> [u8; TYPED_FIELD_WORD_BYTES] {
    let mut word = [0; TYPED_FIELD_WORD_BYTES];
    match kind {
        TypedArrayKind::Float16 => {
            word[..TYPED_FLOAT16_BYTES].copy_from_slice(&f64_to_half(number).to_ne_bytes())
        }
        _ => {
            let element = NativeKind::new(kind)
                .expect("a BigInt element takes a BigInt")
                .element;
            let stored = store_number(
                &mut Concrete::new(std::ptr::null()),
                element,
                word.as_mut_ptr() as u64,
                number.to_bits(),
                (),
            );
            debug_assert!(stored.is_some(), "a concrete store converts every Number");
        }
    }
    word
}

/// Writes `number` as an element of `kind` into `field` (`kind.width()` bytes) in `little_endian`
/// order: `element_word`, byte-swapped where the order differs from the host's.
#[inline(always)]
pub(crate) fn store_element_number(
    kind: TypedArrayKind,
    number: f64,
    field: &mut [u8],
    little_endian: bool,
) {
    let word = element_word(kind, number);
    let width = field.len();
    if little_endian == NATIVE_LITTLE_ENDIAN {
        field.copy_from_slice(&word[..width]);
    } else {
        for (target, source) in field.iter_mut().zip(word[..width].iter().rev()) {
            *target = *source;
        }
    }
}

/// The unsigned integer `field` holds in `little_endian` order (at most eight bytes): a DataView
/// element's bits, the byte-swapped load the Stage rows do not have.
#[inline(always)]
pub(crate) fn field_bits(field: &[u8], little_endian: bool) -> u64 {
    let width = field.len();
    let mut word = [0; TYPED_FIELD_WORD_BYTES];
    if little_endian {
        word[..width].copy_from_slice(field);
        u64::from_le_bytes(word)
    } else {
        word[TYPED_FIELD_WORD_BYTES - width..].copy_from_slice(field);
        u64::from_be_bytes(word)
    }
}

/// Stores the low `field.len()` bytes of `bits` into `field` in `little_endian` order: the
/// inverse of `field_bits`.
#[inline(always)]
pub(crate) fn store_field_bits(field: &mut [u8], bits: u64, little_endian: bool) {
    let width = field.len();
    if little_endian {
        field.copy_from_slice(&bits.to_le_bytes()[..width]);
    } else {
        field.copy_from_slice(&bits.to_be_bytes()[TYPED_FIELD_WORD_BYTES - width..]);
    }
}

/// The relative position of `index` among `length` elements, shared by `Array.prototype.at` and
/// `%TypedArray%.prototype.at`: a negative index counts from the end, and the position lies in
/// `[0, length)` or the answer is `None` (`undefined`). `index` is already a ToIntegerOrInfinity
/// result (an integer, or an infinity that lies outside any length).
#[inline(always)]
pub(crate) fn element_at(index: f64, length: usize) -> Option<usize> {
    let position = if index < 0.0 {
        length as f64 + index
    } else {
        index
    };
    (position >= 0.0 && position < length as f64).then_some(position as usize)
}

/// Writes `element` at `target`, which need not be aligned.
///
/// # Safety
/// `target` is valid for a write of one `T`.
#[inline(always)]
unsafe fn write_raw<T>(target: *mut u8, element: T) {
    // SAFETY: the caller's contract.
    unsafe { target.cast::<T>().write_unaligned(element) }
}

/// Stores an integer `value` as an element of `kind` at `target` (its low bits, clamped for
/// Uint8Clamped), or any Number into a float kind: the hot element store of the cached and
/// quick typed stores. False, storing nothing, for a double into an integer kind
/// (`store_double_element` takes it, out of the hot handler) or any other value.
///
/// Integers and float kinds only: a double arm here, even out of line, kept the matched kind a
/// runtime value and pushed a frame in the hot handler, +2 to +9 Ir per Uint8 store (k16_sieve).
///
/// # Safety
/// `target` is valid for a write of one element of `kind`.
#[inline(always)]
pub unsafe fn store_number_element(kind: TypedArrayKind, target: *mut u8, value: Value) -> bool {
    macro_rules! store {
        ($element:expr) => {
            // SAFETY: the caller's contract.
            unsafe { write_raw(target, $element) }
        };
    }
    match (kind, value.as_int()) {
        (TypedArrayKind::Uint8 | TypedArrayKind::Int8, Some(integer)) => store!(integer as u8),
        (TypedArrayKind::Uint8Clamped, Some(integer)) => {
            store!(integer.clamp(0, i32::from(u8::MAX)) as u8)
        }
        (TypedArrayKind::Uint16 | TypedArrayKind::Int16, Some(integer)) => {
            store!(integer as u16)
        }
        (TypedArrayKind::Uint32 | TypedArrayKind::Int32, Some(integer)) => {
            store!(integer as u32)
        }
        (TypedArrayKind::Float32 | TypedArrayKind::Float64, _) => {
            return unsafe { store_float_element(kind, target, value) };
        }
        _ => return false,
    }
    true
}

/// `store_number_element`'s float arm: a Number stored as the binary32 or binary64 element of
/// `kind` (binary32 rounded); false for a value that is no Number.
///
/// # Safety
/// As `store_number_element`.
#[inline(always)]
unsafe fn store_float_element(kind: TypedArrayKind, target: *mut u8, value: Value) -> bool {
    let Some(number) = value.as_number() else {
        return false;
    };
    // SAFETY: the caller's contract, for each arm.
    unsafe {
        if kind == TypedArrayKind::Float32 {
            write_raw(target, number as f32)
        } else {
            write_raw(target, number)
        }
    }
    true
}

/// `store_number_element`'s other half: a non-integer Number into an integer kind, ToUint32's low
/// bits or ToUint8Clamp of the double; false for a value that is no Number or a kind with no
/// conversion here. The hot store tries `store_number_element` first, then this.
///
/// # Safety
/// As `store_number_element`.
#[inline(always)]
pub unsafe fn store_double_element(kind: TypedArrayKind, target: *mut u8, value: Value) -> bool {
    use crate::value::{number_to_u32, number_to_uint8_clamp};
    let Some(number) = value.as_number() else {
        return false;
    };
    // SAFETY: the caller's contract, for each arm.
    unsafe {
        match kind {
            TypedArrayKind::Uint8 | TypedArrayKind::Int8 => {
                write_raw(target, number_to_u32(number) as u8)
            }
            TypedArrayKind::Uint8Clamped => write_raw(target, number_to_uint8_clamp(number)),
            TypedArrayKind::Uint16 | TypedArrayKind::Int16 => {
                write_raw(target, number_to_u32(number) as u16)
            }
            TypedArrayKind::Uint32 | TypedArrayKind::Int32 => {
                write_raw(target, number_to_u32(number))
            }
            _ => return false,
        }
    }
    true
}
