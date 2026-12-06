//! TypedArray element access: element lanes.

use super::*;

impl Vm {
    /// `typed_array_get` of a non-BigInt typed array, which allocates nothing: the element,
    /// or `undefined` past the end or of a detached buffer. One read of the view's cell, and
    /// an integer element's value made as an integer, so an index loop over a `Uint8Array`
    /// (ws's frame masking) converts through no float. `None` for any other object.
    #[inline]
    pub(in crate::vm) fn typed_array_number_element(
        &self,
        object: Value,
        index: usize,
    ) -> Option<Value> {
        let view = self.typed_array_view(object)?;
        let kind = view.kind;
        if kind.is_bigint() {
            return None;
        }
        let Some(word) = self.typed_field(&view, index) else {
            return Some(Value::UNDEFINED);
        };
        let field = &word[..kind.width()];
        Some(match element_integer(kind, field) {
            Some(integer) => Value::integer(integer),
            None => Value::number(element_number(kind, field, NATIVE_LITTLE_ENDIAN)),
        })
    }

    /// A lane loop's view of the typed array `object`'s elements: its first element's address,
    /// element count and kind, which native code reads (and, `writable`, replaces) in place
    /// until the loop calls out. Only an attached buffer of Number elements this heap holds
    /// qualifies, and to write, one the buffer owns alone (`BufferBytes::mut_in_lane`), so no
    /// store copies or moves it; anything else stays on the general path.
    pub fn typed_array_elements_in_lane(
        &mut self,
        object: Value,
        writable: bool,
    ) -> Option<(*mut u8, usize, TypedArrayKind)> {
        let view = self.typed_array_view(object)?;
        if view.kind.is_bigint() || view.kind == TypedArrayKind::Float16 {
            return None;
        }
        let Some(Cell::ArrayBuffer {
            bytes,
            detached: false,
            ..
        }) = self.core.heap.get_mut(view.buffer)
        else {
            return None;
        };
        let (base, byte_length) = if writable {
            let store = bytes.mut_in_lane()?;
            (store.as_mut_ptr(), store.len())
        } else {
            match bytes.read() {
                crate::heap::BufferRead::Borrowed(store) => {
                    (store.as_ptr().cast_mut(), store.len())
                }
                _ => return None,
            }
        };
        let length = view.length_within(byte_length);
        Some((
            base.wrapping_add(if length == 0 { 0 } else { view.offset }),
            length,
            view.kind,
        ))
    }

    /// The Number at `index` of the typed array `object` of `kind`, read by the staged element row
    /// over the view's native record (`typed_elements`), the same loads native code makes; the
    /// VM publishes the record when the proof asks for it. `None` for a kind with no native
    /// element, a view that cannot be addressed or an index past its elements, which the
    /// general read answers.
    pub(super) fn staged_typed_number(
        &mut self,
        object: Value,
        kind: TypedArrayKind,
        index: usize,
    ) -> Option<f64> {
        crate::staged::typed_elements::NativeKind::new(kind)?;
        let directory = self.core.heap.typed_view_directory();
        let prove = || crate::staged::typed_view::concrete_typed_view(directory, object);
        let view = prove().or_else(|| self.publish_typed_view(object).then(prove).flatten())?;
        crate::staged::typed_view::concrete_typed_read(view, index).map(f64::from_bits)
    }

    /// The slow arm of the staged typed view proof: publishes the elements of the typed array or DataView
    /// `object` in its record's native prefix as its buffer is now, which stays true until the next buffer
    /// event (`buffer_relocations`); a view native code cannot address is withdrawn instead. Whether it is
    /// addressable.
    pub fn publish_typed_view(&mut self, object: Value) -> bool {
        if matches!(self.core.heap.get(object), Some(Cell::TypedArray { object, .. } | Cell::DataView { object, .. }) if object.native.is_retracted())
        {
            return false;
        }
        let unshared = self.view_elements_in_lane(object, true);
        let published = unshared
            .or_else(|| self.view_elements_in_lane(object, false))
            .and_then(|(data, length)| {
                Some((data, u32::try_from(i32::try_from(length).ok()?).ok()?))
            });
        let record = match self.core.heap.get_mut(object) {
            Some(Cell::TypedArray { object, .. } | Cell::DataView { object, .. }) => object,
            _ => return false,
        };
        match published {
            Some((data, length)) => record.native.publish(data, length, unshared.is_some()),
            None => record.native.retract(),
        }
        published.is_some()
    }

    /// The elements of the typed array or DataView `object` as native code reads them (`publish_typed_view`): the first
    /// element's address and their count, over bytes that `writable` lets it store to.
    pub(super) fn view_elements_in_lane(
        &mut self,
        object: Value,
        writable: bool,
    ) -> Option<(*mut u8, usize)> {
        if matches!(self.core.heap.get(object), Some(Cell::DataView { .. })) {
            return self.data_view_elements_in_lane(object, writable);
        }
        self.typed_array_elements_in_lane(object, writable)
            .map(|(data, length, _)| (data, length))
    }

    /// The bytes of the DataView `object` as native code reads them: its view's first byte and its byte length, for a view of
    /// fixed length that lies inside its buffer's bytes. Over a store, the buffer must be mutable and owned alone
    /// (`BufferBytes::mut_in_lane`). A length-tracking view or one out of its buffer's bounds has no such elements.
    pub(super) fn data_view_elements_in_lane(
        &mut self,
        object: Value,
        writable: bool,
    ) -> Option<(*mut u8, usize)> {
        let Some(Cell::DataView {
            buffer,
            object: view,
            length,
        }) = self.core.heap.get(object)
        else {
            return None;
        };
        let (buffer, offset, length) = (*buffer, view.offset, length.get()?);
        let end = offset.checked_add(length)?;
        let Some(Cell::ArrayBuffer {
            bytes,
            detached: false,
            immutable,
            ..
        }) = self.core.heap.get_mut(buffer)
        else {
            return None;
        };
        let (base, byte_length) = Self::data_view_store(bytes, *immutable, writable)?;
        (end <= byte_length).then(|| (base.wrapping_add(offset), length))
    }

    /// The first byte and the length of a buffer's store, for a view that writes it (`writable`, which
    /// needs a mutable store owned alone) or reads it; `None` where the view may not reach it.
    fn data_view_store(
        bytes: &mut crate::heap::BufferBytes,
        immutable: bool,
        writable: bool,
    ) -> Option<(*mut u8, usize)> {
        if writable {
            if immutable {
                return None;
            }
            let store = bytes.mut_in_lane()?;
            Some((store.as_mut_ptr(), store.len()))
        } else {
            match bytes.read() {
                crate::heap::BufferRead::Borrowed(store) => {
                    Some((store.as_ptr().cast_mut(), store.len()))
                }
                _ => None,
            }
        }
    }

    /// `get_index` of a BigInt typed array at an index key (the BigInt it allocates); `None` for any other read.
    pub fn bigint_typed_element(&mut self, object: Value, key: Value) -> Option<Value> {
        // One cell read decides the kind; a Number kind's or any other object's read declines here.
        let view = self
            .typed_array_view(object)
            .filter(|view| view.kind.is_bigint())?;
        let index = self.array_index_key(key)? as usize;
        let Some(bytes) = self.typed_field(&view, index) else {
            return Some(Value::UNDEFINED);
        };
        Some(self.bigint_element(view.kind, bytes))
    }

    /// A BigInt kind's element word as its one-digit BigInt, made in place: no `num_bigint` value and its
    /// digit vector.
    #[inline(always)]
    pub(super) fn bigint_element(&mut self, kind: TypedArrayKind, bytes: [u8; 8]) -> Value {
        let (word, signed) = (u64::from_ne_bytes(bytes), kind == TypedArrayKind::BigInt64);
        let negative = signed && (word as i64) < 0;
        self.core
            .heap
            .alloc(Cell::BigInt(crate::bigint::JsBigInt::from_digits(
                negative,
                &[if negative {
                    (word as i64).unsigned_abs()
                } else {
                    word
                }],
            )))
    }
}
