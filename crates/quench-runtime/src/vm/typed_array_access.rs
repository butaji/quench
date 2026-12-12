use super::*;
use crate::staged::typed_elements::{
    NATIVE_LITTLE_ENDIAN, element_integer, element_number, find_number_element, native_word,
    store_double_element, store_element_number, store_number_element,
};

mod element_get;
mod element_lanes;
mod element_set;
mod embedding_buffers;
mod fill_and_copy;
mod kind_and_bounds;
mod value_conversion;

const MAX_TYPED_ARRAY_ELEMENT_WIDTH: usize = std::mem::size_of::<u64>();
/// The bytes of an Int16 or Uint16 element (ECMA-262 TypedArray element sizes).
const HALF_WORD_ELEMENT_WIDTH: usize = std::mem::size_of::<u16>();
/// The bytes of an Int32, Uint32 or Float32 element (ECMA-262 TypedArray element sizes).
const WORD_ELEMENT_WIDTH: usize = std::mem::size_of::<u32>();

pub(super) enum TypedArrayElement {
    /// A BigInt element's value modulo 2^64, two's complement (ToBigInt64 / ToBigUint64).
    BigInt(u64),
    Number(f64),
}

mod element_conversion;

#[cfg(test)]
mod backing_address_tests;

/// A typed array's view of its buffer, as an element access reads it (`Vm::typed_array_view`).
#[derive(Clone, Copy)]
pub(in crate::vm) struct TypedArrayView {
    pub(in crate::vm) kind: TypedArrayKind,
    pub(in crate::vm) buffer: Value,
    pub(in crate::vm) offset: usize,
    pub(in crate::vm) length: crate::heap::ViewLength,
}

impl TypedArrayView {
    /// The elements an attached buffer of `byte_length` bytes holds, as
    /// `Vm::typed_array_length` derives them: a length-tracking view covers the buffer past its
    /// offset, a fixed one covers none of it once the buffer shrank below its end.
    #[inline(always)]
    fn length_within(self, byte_length: usize) -> usize {
        self.length
            .within(self.offset, self.kind.width(), byte_length)
            .unwrap_or(0)
    }

    /// The byte offset of element `index` in an attached buffer of `byte_length` bytes, or
    /// `None` past the array's length (`length_within`).
    #[inline(always)]
    fn element(self, index: usize, byte_length: usize) -> Option<usize> {
        (index < self.length_within(byte_length)).then(|| self.offset + index * self.kind.width())
    }

    /// Element count when `self` is a non-BigInt, fixed-length view on an attached, non-resizable
    /// buffer in `heap`; `None` for any resizable, detached, tracking, or BigInt view.
    pub(in crate::vm) fn plain_fixed_length(self, heap: &crate::heap::Heap) -> Option<usize> {
        if self.kind.is_bigint() {
            return None;
        }
        let length = self.length.get()?;
        matches!(
            heap.get(self.buffer),
            Some(Cell::ArrayBuffer {
                detached: false,
                resizable: false,
                ..
            })
        )
        .then_some(length)
    }

    /// Byte range `[offset, offset + length * width)` occupied inside the backing buffer.
    pub(in crate::vm) fn byte_range(self, length: usize) -> std::ops::Range<usize> {
        let end = self
            .offset
            .saturating_add(length.saturating_mul(self.kind.width()));
        self.offset..end
    }
}

/// Writes the first `width` bytes of `encoded` at `start` of `store`, as fixed-width moves:
/// a slice copy of the element's runtime width is a `memcpy` call.
#[inline(always)]
fn store_element(
    store: &mut [u8],
    start: usize,
    width: usize,
    encoded: &[u8; MAX_TYPED_ARRAY_ELEMENT_WIDTH],
) {
    fn fixed<const WIDTH: usize>(
        store: &mut [u8],
        start: usize,
        encoded: &[u8; MAX_TYPED_ARRAY_ELEMENT_WIDTH],
    ) {
        let source: &[u8; WIDTH] = encoded[..WIDTH]
            .try_into()
            .expect("an element fits the encoding");
        store[start..start + WIDTH].copy_from_slice(source);
    }
    match width {
        1 => store[start] = encoded[0],
        HALF_WORD_ELEMENT_WIDTH => fixed::<HALF_WORD_ELEMENT_WIDTH>(store, start, encoded),
        WORD_ELEMENT_WIDTH => fixed::<WORD_ELEMENT_WIDTH>(store, start, encoded),
        _ => fixed::<MAX_TYPED_ARRAY_ELEMENT_WIDTH>(store, start, encoded),
    }
}

/// `typed_element_quick`'s `KIND` for a site that has seen more than one kind.
pub const ANY_TYPED_KIND: usize = usize::MAX;

/// `kind` where it is the site's `KIND`, as a constant the element access is compiled for;
/// any kind under `ANY_TYPED_KIND`.
#[inline(always)]
fn typed_kind<const KIND: usize>(kind: TypedArrayKind) -> Option<TypedArrayKind> {
    if KIND == ANY_TYPED_KIND {
        return Some(kind);
    }
    let constant = crate::heap::TYPED_ARRAYS[KIND % TypedArrayKind::COUNT].kind;
    (kind == constant).then_some(constant)
}

/// `store_number_element` of any Number, a double into an integer kind by `store_double_element`
/// (both in `staged::typed_elements`).
///
/// # Safety
/// As `store_number_element`.
#[inline(always)]
unsafe fn store_any_number(kind: TypedArrayKind, target: *mut u8, value: Value) -> bool {
    // SAFETY: the caller's contract.
    unsafe {
        store_number_element(kind, target, value) || store_double_element(kind, target, value)
    }
}

/// How many views `TypedViewCache` holds, a power of two: a view's slot index picks its entry.
const TYPED_VIEW_ENTRIES: usize = 64; // AUDIT(TOD-2538 #32) open work order (do it, then delete this comment; never delete it unfixed): replace this 64-entry direct map and VIEW_EPOCH with view facts stored in the typed-array cell, updated by buffer detach and resize.

/// The element addresses of recently accessed typed array views, by view: what a lane
/// element access reads after one compare of the view and one of the epoch, where the general
/// access reads the view's cell and its buffer's cell (`Vm::typed_cached_element`). An entry
/// holds while the view epoch it was made at is current (`heap::view_epoch`), which every
/// event that could move, unshare, detach or resize a store, or reuse a slot, ends.
pub(super) struct TypedViewCache([TypedViewEntry; TYPED_VIEW_ENTRIES]);

impl Default for TypedViewCache {
    fn default() -> Self {
        Self([TypedViewEntry::EMPTY; TYPED_VIEW_ENTRIES])
    }
}

#[derive(Clone, Copy)]
struct TypedViewEntry {
    /// The view's value bits.
    view: u64,
    /// The view epoch the entry was made at.
    epoch: u64,
    /// The view's first element.
    elements: *mut u8,
    /// The view's element count, below 2^31 (`Value::int_key_offset`); zero for an empty entry.
    length: usize,
    kind: TypedArrayKind,
    /// Whether the view's buffer is owned alone and mutable, so stores write `elements`.
    writable: bool,
}

impl TypedViewEntry {
    const EMPTY: Self = Self {
        view: 0,
        epoch: u64::MAX,
        elements: std::ptr::null_mut(),
        length: 0,
        kind: TypedArrayKind::Uint8,
        writable: false,
    };
}

impl TypedViewCache {
    #[inline(always)]
    fn entry(&self, view: Value) -> &TypedViewEntry {
        &self.0[view.to_bits() as usize % TYPED_VIEW_ENTRIES]
    }
}

impl Vm {
    /// The element count of the typed array `object` from its current cached entry
    /// (`TypedViewCache`): what its intrinsic `length` getter answers, where the entry holds,
    /// since every event that could detach, resize or move its buffer ends the view epoch.
    #[inline(always)]
    pub(super) fn typed_cached_length(&self, object: Value) -> Option<Value> {
        let entry = self.native.typed_views.entry(object);
        // `fill_typed_view` clamps the count to `i32::MAX`: a longer view takes the full read.
        (entry.view == object.to_bits()
            && entry.epoch == crate::heap::view_epoch()
            && entry.length < i32::MAX as usize)
            .then(|| Value::length(entry.length))
    }

    /// A typed element store through the cached entry of `object` (as `typed_cached_element`), of
    /// a writable view: an integer, or any Number into a float kind. False leaves the store to
    /// the caller's slower path (`typed_cached_store_number` first).
    #[inline(always)]
    pub fn typed_cached_store<const KIND: usize>(
        &mut self,
        object: Value,
        key: Value,
        value: Value,
    ) -> bool {
        let Some((kind, element)) = self.typed_cached_slot::<KIND>(object, key) else {
            return false;
        };
        // SAFETY: `typed_cached_slot` proved one element of `kind` writable at `element`.
        unsafe { store_number_element(kind, element, value) }
    }

    /// `typed_cached_store` of any Number, a double into an integer kind included
    /// (`store_double_element`): the store-miss handler's first try, before it refills the entry.
    #[inline(always)]
    pub fn typed_cached_store_number<const KIND: usize>(
        &mut self,
        object: Value,
        key: Value,
        value: Value,
    ) -> bool {
        let Some((kind, element)) = self.typed_cached_slot::<KIND>(object, key) else {
            return false;
        };
        // SAFETY: as `typed_cached_store`.
        unsafe { store_any_number(kind, element, value) }
    }

    /// The kind and element address at `key` of the current, writable cached entry of
    /// `object`, a view of kind `KIND` (`typed_kind`); `None` otherwise.
    #[inline(always)]
    fn typed_cached_slot<const KIND: usize>(
        &mut self,
        object: Value,
        key: Value,
    ) -> Option<(TypedArrayKind, *mut u8)> {
        let entry = self.native.typed_views.entry(object);
        if entry.view != object.to_bits()
            || entry.epoch != crate::heap::view_epoch()
            || !entry.writable
        {
            return None;
        }
        let kind = typed_kind::<KIND>(entry.kind)?;
        let index = key.int_key_offset();
        if index >= entry.length {
            return None;
        }
        // SAFETY: the entry is current and writable, so `elements` holds `length` elements of
        // `kind` in a store this view's buffer owns alone (`fill_typed_view`).
        Some((kind, unsafe { entry.elements.add(index * kind.width()) }))
    }

    /// Makes the cached entry of the typed array `object` (`TypedViewCache`) at the current
    /// view epoch: a fixed length view of Number elements inside an attached buffer whose
    /// store this heap owns, writable when the buffer owns it alone and is mutable. Any other
    /// object leaves the cache as it is.
    #[inline(never)]
    /// The first element's address of a view of `length` elements at `offset` in `bytes`, and whether
    /// it is writable; `None` when the view does not lie inside the buffer's storage.
    fn view_storage(
        bytes: &mut crate::heap::BufferBytes,
        offset: usize,
        length: usize,
        width: usize,
        immutable: bool,
    ) -> Option<(*mut u8, bool)> {
        match bytes.mut_in_lane() {
            Some(store) if offset.saturating_add(length.saturating_mul(width)) <= store.len() => {
                // SAFETY: the view lies inside the store (checked just above).
                Some((unsafe { store.as_mut_ptr().add(offset) }, !immutable))
            }
            Some(_) => None,
            None => match bytes.owned() {
                Some(store)
                    if offset.saturating_add(length.saturating_mul(width)) <= store.len() =>
                {
                    // SAFETY: as above; read only (`writable` false).
                    Some((unsafe { store.as_ptr().add(offset) }.cast_mut(), false))
                }
                _ => None,
            },
        }
    }

    pub fn fill_typed_view(&mut self, object: Value) {
        let Some(Cell::TypedArray {
            object: view,
            buffer,
            length,
        }) = self.heap.get(object)
        else {
            return;
        };
        let (kind, offset, buffer) = (view.native.kind(), view.offset, *buffer);
        let Some(length) = length.get() else {
            return;
        };
        if kind.is_bigint() || kind == TypedArrayKind::Float16 {
            return;
        }
        let Some(Cell::ArrayBuffer {
            bytes,
            detached: false,
            immutable,
            ..
        }) = self.heap.buffer_bytes_mut(buffer)
        else {
            return;
        };
        let immutable = *immutable;
        let width = kind.width();
        let Some((elements, writable)) =
            Self::view_storage(bytes, offset, length, width, immutable)
        else {
            return;
        };
        self.cache_typed_view(object, elements, length, kind, writable);
    }

    /// Stores the cache entry of view `object` at its slot, stamped with the current view epoch.
    fn cache_typed_view(
        &mut self,
        object: Value,
        elements: *mut u8,
        length: usize,
        kind: TypedArrayKind,
        writable: bool,
    ) {
        let slot = object.to_bits() as usize % TYPED_VIEW_ENTRIES;
        self.native.typed_views.0[slot] = TypedViewEntry {
            view: object.to_bits(),
            epoch: crate::heap::view_epoch(),
            elements,
            length: length.min(i32::MAX as usize),
            kind,
            writable,
        };
    }
}

/// A loop kernel's view of a typed array's elements (`Vm::typed_array_span`).
#[derive(Clone, Copy)]
pub struct TypedSpan {
    /// The first element's byte.
    pub first: *mut u8,
    pub kind: TypedArrayKind,
    pub length: usize,
    /// Whether a store may write the elements in place: the buffer's bytes are this
    /// buffer's alone and mutable.
    pub writable: bool,
    /// The buffer's bytes, which two views over one buffer share.
    pub store: (usize, usize),
}

impl Vm {
    /// The elements of the fixed-length typed array `object` of a Number kind, as a loop
    /// kernel reads and writes them without guest code; `None` for any other value, a
    /// detached, length-tracking, shared or Wasm buffer, or a BigInt or Float16 kind. Valid
    /// while nothing allocates, detaches or resizes.
    pub fn typed_array_span(&mut self, object: Value) -> Option<TypedSpan> {
        let Some(Cell::TypedArray {
            object: view,
            buffer,
            length,
        }) = self.heap.get(object)
        else {
            return None;
        };
        let (kind, offset, buffer, length) =
            (view.native.kind(), view.offset, *buffer, length.get()?);
        if matches!(
            kind,
            TypedArrayKind::BigInt64 | TypedArrayKind::BigUint64 | TypedArrayKind::Float16
        ) {
            return None;
        }
        let (store, store_length, writable) = self.span_store_of(buffer)?;
        if offset.checked_add(length.checked_mul(kind.width())?)? > store_length {
            return None;
        }
        // SAFETY: the view lies inside the store (checked above).
        let first = unsafe { store.add(offset) };
        Some(TypedSpan {
            first,
            kind,
            length,
            writable,
            store: (store as usize, store_length),
        })
    }

    /// The store a span over `buffer` reads and, when the buffer owns it alone and is mutable, writes:
    /// its first byte, its length and whether it is writable (`None` for a detached, shared or Wasm buffer).
    fn span_store_of(&mut self, buffer: Value) -> Option<(*mut u8, usize, bool)> {
        let Some(Cell::ArrayBuffer {
            bytes,
            detached: false,
            immutable,
            ..
        }) = self.heap.buffer_bytes_mut(buffer)
        else {
            return None;
        };
        let immutable = *immutable;
        let (store, writable) = match bytes.mut_in_lane().filter(|_| !immutable) {
            Some(store) => (store.as_mut_ptr(), store.len()),
            None => (bytes.owned()?.as_ptr().cast_mut(), usize::MAX),
        };
        if writable == usize::MAX {
            let length = bytes.owned()?.len();
            Some((store, length, false))
        } else {
            Some((store, writable, true))
        }
    }
}
