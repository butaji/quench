use super::*;
use crate::staged::typed_elements::{
    NATIVE_LITTLE_ENDIAN, NativeKind, element_integer, element_number, find_number_element,
    native_word, store_element_number, store_number_element,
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
            Some(Cell::ArrayBuffer { state, .. }) if !state.detached() && !state.resizable()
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
        let Some(Cell::ArrayBuffer { bytes, state, .. }) = self.heap.buffer_bytes_mut(buffer)
        else {
            return;
        };
        if state.detached() {
            return;
        }
        let immutable = state.immutable();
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
