//! TypedArray element access: element set.

use super::*;

impl Vm {
    pub(in crate::vm) fn set_through_typed_array_prototype(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        atom: Atom,
        value: Value,
    ) -> Result<Option<bool>, JsError> {
        let name = self.atom_name(atom);
        let Some(index) = canonical_numeric_index(&name) else {
            return Ok(None);
        };
        let key = self.core.heap.alloc_string(name.into());
        let mut current = self
            .object_data(receiver)
            .map_or(Value::NULL, |data| data.proto());
        let mut visited = std::collections::HashSet::new();
        while !current.is_null() && visited.insert(current) {
            match self.core.heap.get(current) {
                Some(Cell::TypedArray { .. }) => {
                    return match index {
                        Some(index) => self.typed_array_set(p, current, index, value).map(Some),
                        None => Ok(Some(false)),
                    };
                }
                Some(Cell::Proxy { .. }) => return Ok(None),
                _ => {}
            }
            if !self
                .object_get_own_property_descriptor(p, &[current, key])?
                .is_undefined()
            {
                return Ok(None);
            }
            current = self.object_get_prototype_of(p, current)?;
        }
        Ok(None)
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn typed_array_set(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        index: usize,
        value: Value,
    ) -> Result<bool, JsError> {
        let Some(kind) = self.typed_array_kind(object) else {
            return Ok(false);
        };
        if self.typed_array_set_number(object, index, value) {
            return Ok(true);
        }
        let object = self.core.heap.root(object);
        let outcome = (|| {
            let value = self.typed_array_convert_value(p, kind, value)?;
            let object = self.core.heap.root_value(object).unwrap();
            Ok(self.typed_array_write_element(object, index, &value))
        })();
        self.core.heap.release_root(object);
        outcome
    }

    /// `typed_array_set` of a Number into a typed array of Number content: its ToNumber has no
    /// effect, so the write needs neither a root nor a conversion. False leaves the store to
    /// `typed_array_set`.
    pub fn typed_array_set_number(&mut self, object: Value, index: usize, value: Value) -> bool {
        if let Some(integer) = value.as_int()
            && self.typed_array_set_integer(object, index, integer)
        {
            return true;
        }
        let Some(number) = value.as_number() else {
            return false;
        };
        match self.typed_array_view(object) {
            Some(view) if !view.kind.is_bigint() => {
                self.typed_array_write_view(view, index, &TypedArrayElement::Number(number));
                true
            }
            _ => false,
        }
    }

    /// A store of a BigInt primitive at an index of a BigInt64Array or BigUint64Array: the
    /// value's low 64 bits (ToBigInt64 / ToBigUint64), which run no guest code. False leaves
    /// any other store to the general write.
    pub fn typed_array_set_bigint(&mut self, object: Value, index: usize, value: Value) -> bool {
        let Some(Cell::BigInt(integer)) = self.core.heap.get(value) else {
            return false;
        };
        let bits = integer.wrapping_u64();
        match self.typed_array_view(object) {
            Some(view) if view.kind.is_bigint() => {
                self.typed_array_write_view(view, index, &TypedArrayElement::BigInt(bits));
                true
            }
            _ => false,
        }
    }

    /// The bytes of `buffer` a view writes alone (`BufferBytes::mut_in_lane`), with whether the buffer is
    /// resizable; `None` for a detached buffer or a store another cell shares.
    fn owned_mutable_store(&mut self, buffer: Value) -> Option<(&mut [u8], bool)> {
        let Some(Cell::ArrayBuffer {
            bytes,
            detached: false,
            resizable,
            ..
        }) = self.core.heap.buffer_bytes_mut(buffer)
        else {
            return None;
        };
        let resizable = *resizable;
        Some((bytes.mut_in_lane()?, resizable))
    }

    /// `typed_array_set_number` of an integer into an integer typed array whose buffer the
    /// view owns alone (`BufferBytes::mut_in_lane`): an integer's ToInt8 through ToUint32 is its low
    /// bytes, and Uint8Clamped clamps it. False leaves the store to the general write.
    #[inline]
    pub(super) fn typed_array_set_integer(
        &mut self,
        object: Value,
        index: usize,
        integer: i32,
    ) -> bool {
        let Some(view) = self.typed_array_view(object) else {
            return false;
        };
        let Some(width) = integer_element_width(view.kind) else {
            return false;
        };
        let Some((store, resizable)) = self.owned_mutable_store(view.buffer) else {
            return false;
        };
        // A fixed view of a fixed buffer is in bounds by its length; past it nothing is written.
        let start = match view.length.get() {
            Some(length) if !resizable => (index < length).then(|| view.offset + index * width),
            _ => view.element(index, store.len()),
        };
        if let Some(start) = start {
            // SAFETY: `start` is an element of `view` in the store, so its `width` bytes are in bounds
            // (the slice checks them), and an integer kind's element store takes the integer.
            unsafe {
                store_number_element(
                    view.kind,
                    store[start..start + width].as_mut_ptr(),
                    Value::integer(integer),
                )
            };
        }
        true
    }

    pub(in crate::vm) fn typed_array_write_element(
        &mut self,
        object: Value,
        index: usize,
        value: &TypedArrayElement,
    ) -> bool {
        let Some(view) = self.typed_array_view(object) else {
            return false;
        };
        self.typed_array_write_view(view, index, value);
        true
    }

    /// Writes element `index` of the typed array `view` describes; an index past its
    /// current length, or a detached or shrunken buffer, writes nothing.
    pub(super) fn typed_array_write_view(
        &mut self,
        view: TypedArrayView,
        index: usize,
        value: &TypedArrayElement,
    ) {
        let encoded = Self::typed_array_element_bytes(view.kind, value);
        let Some(Cell::ArrayBuffer {
            bytes,
            detached: false,
            ..
        }) = self.core.heap.buffer_bytes_mut(view.buffer)
        else {
            return;
        };
        // An owned store no other cell shares is written in place (`BufferBytes::mut_in_lane`);
        // any other is unshared or locked first.
        if let Some(store) = bytes.mut_in_lane() {
            if let Some(start) = view.element(index, store.len()) {
                store_element(store, start, view.kind.width(), &encoded);
            }
            return;
        }
        if let Some(start) = view.element(index, bytes.len()) {
            store_element(&mut bytes.make_mut(), start, view.kind.width(), &encoded);
        }
    }
}

/// The index a canonical numeric string names: `None` when `name` is not a canonical numeric
/// string at all, `Some(None)` when it is one that is no array index.
fn canonical_numeric_index(name: &str) -> Option<Option<usize>> {
    let number = name
        .parse::<f64>()
        .ok()
        .filter(|number| crate::number_to_string::format(*number) == name || name == "-0")?;
    Some(
        name.parse::<usize>()
            .ok()
            .filter(|index| index.to_string() == name && number == *index as f64),
    )
}

/// The byte width of an integer element kind, the kinds an integer store writes in place (`None` for any
/// other kind, whose store takes the general write).
fn integer_element_width(kind: TypedArrayKind) -> Option<usize> {
    match kind {
        TypedArrayKind::Uint8Clamped | TypedArrayKind::Uint8 | TypedArrayKind::Int8 => {
            Some(size_of::<u8>())
        }
        TypedArrayKind::Uint16 | TypedArrayKind::Int16 => Some(size_of::<u16>()),
        TypedArrayKind::Uint32 | TypedArrayKind::Int32 => Some(size_of::<u32>()),
        _ => None,
    }
}
