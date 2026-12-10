//! array index access: element reads.

use super::*;

impl Vm {
    pub(in crate::vm) fn primitive_prototype(&self, value: Value) -> Option<Value> {
        if self.heap.is_string(value) {
            return Some(self.proto.string);
        }
        let native = match self.heap.get(value) {
            _ if self.heap.is_symbol(value) => Native::Symbol,
            Some(Cell::BigInt(_)) => Native::BigInt,
            _ if value.as_bool().is_some() => Native::Boolean,
            _ if value.as_number().is_some()
                || matches!(self.heap.get(value), Some(Cell::ExactInt64(_))) =>
            {
                Native::Number
            }
            _ => return None,
        };
        self.realm
            .intrinsics
            .builtin_prototypes
            .get(&(self.realm.globals, native))
            .copied()
            .or_else(|| {
                (native == Native::Number && !self.proto.number.is_null())
                    .then_some(self.proto.number)
            })
    }

    pub(in crate::vm) fn require_object_coercible(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<(), JsError> {
        if value.is_null() || value.is_undefined() {
            return Err(self.type_error(p, "cannot convert null or undefined to object".into()));
        }
        Ok(())
    }

    #[inline(always)]
    /// A string's, or its wrapper's, own integer index (String exotic [[GetOwnProperty]]): the
    /// one-unit string at `index`, or `None` past its end, where lookup continues on the
    /// prototype.
    pub(in crate::vm) fn string_index_value(
        &mut self,
        string: Value,
        index: usize,
    ) -> Option<Value> {
        let text = self
            .heap
            .string(string)
            .or_else(|| self.heap.string(self.string_wrapper_primitive(string)?))?;
        let unit = text.unit_at(index)?;
        // An ASCII unit's string is shared (`ascii_unit_string`), as `charAt`'s is.
        Some(match self.ascii_unit_string(unit) {
            Some(shared) => shared,
            None => self.heap.alloc_string(JsString::from_units(&[unit])),
        })
    }

    /// `get_index` of a string at an integer key inside its length: the one-unit string
    /// there (`string_index_value`). `None` for any other read.
    pub fn string_element(&mut self, string: Value, key: Value) -> Option<Value> {
        // An int32 key into flat ASCII text, as `s[i]` in a scan: the byte's shared string,
        // read in place with no unit view built.
        if let Some(index) = key.as_int()
            && let Some(text) = self.heap.string(string)
            && let Some(super::super::wtf16::Units::Ascii(bytes)) = text.existing_units()
        {
            let byte = *bytes.get(usize::try_from(index).ok()?)?;
            return Some(self.ascii_byte_string(byte));
        }
        let index = key.as_number().filter(|number| {
            number.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(number)
        })?;
        self.string_index_value(string, index as usize)
    }

    /// `get_index` of a typed array at an index key where it allocates nothing: an element
    /// of a non-BigInt kind, or `undefined` past the end. `None` for any other read.
    pub fn plain_typed_element(&mut self, object: Value, key: Value) -> Option<Value> {
        self.typed_array_number_element(object, self.array_index_key(key)? as usize)
    }

    #[inline(never)]
    pub(super) fn get_index_slow(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
    ) -> Result<Value, JsError> {
        if object.is_null() || object.is_undefined() {
            // A rejected base never invokes a property-key object's conversion hooks.
            let property = if self.is_object_like(key) {
                None
            } else if let Some(description) = self.heap.symbol_data(key) {
                Some(format!("Symbol({})", description.as_deref().unwrap_or("")))
            } else {
                Some(self.to_string(p, key)?)
            };
            return Err(self.nullish_property_error(p, object, property.as_deref()));
        }
        if p.key_rule == crate::bytecode::KeyRule::TypedValue {
            return self.typed_index_read(p, object, key);
        }
        let key = if self.heap.is_string(key) || self.heap.is_symbol(key) {
            key
        } else {
            self.to_property_key(p, key)?
        };
        if self.heap.is_symbol(key) {
            return self.get_symbol_property_with_receiver(p, object, key, object);
        }
        if let Some((target, handler)) = self.proxy_parts(object) {
            return self.proxy_get_key_value(p, target, handler, object, key);
        }
        let atom = self.key_atom(p, key)?;
        self.get_property(p, object, atom)
    }

    /// `absent_array_element` of an array base only: `None` at once for any other base, so a
    /// read that asks it before the typed and string probes costs those bases one heap read.
    #[inline]
    pub fn array_hole_element(&self, base: Value, key: Value) -> Option<Value> {
        self.heap.array(base)?;
        self.absent_array_element(base, key)
    }

    /// `base[key]` for a non-negative integer key that neither an ordinary object or array
    /// `base` nor anything on its prototype chain holds: `undefined`, as [[Get]] finds it. An
    /// object on the chain holds the index as an element of an array, as a property keyed by
    /// the index's canonical atom (`shape_names_index`), or through exotic behaviour, where
    /// this declines.
    pub fn absent_array_element(&self, base: Value, key: Value) -> Option<Value> {
        let index = usize::try_from(key.as_int()?).ok()?;
        let mut current = base;
        loop {
            let data = self.object_data(current)?;
            self.own_element_absent(current, data, index)?;
            let base_checked = current == base;
            current = data.proto();
            // Past the base, its prototype chain is proved once or walked.
            if current.is_null() || (base_checked && self.chain_holds_no_index(current)) {
                return Some(Value::UNDEFINED);
            }
        }
    }

    /// Whether the own state of `current` that is not an element settles a read of `index` by
    /// itself: indexed descriptors, exotic behaviour, or a property keyed by the index's atom.
    fn own_state_decides_index(&self, current: Value, data: &Object, index: usize) -> bool {
        data.has_indexed_descriptors()
            || data.is_arguments_object()
            || data.boxed_primitive().is_some()
            || data.is_module_namespace()
            || data.deferred_module().is_some()
            || data.has_value_keys()
            || data.has_meta_descriptor()
            || self
                .heap
                .array(current)
                .is_some_and(|array| index < array.origin())
            || self
                .heap
                .sparse_get(current, index)
                .is_some_and(|value| !value.is_deleted())
            || self.shape_names_index(data.shape(), index)
    }

    /// `Some(())` when `current` holds no present element or decisive own state at `index`;
    /// `None` declines the read.
    fn own_element_absent(&self, current: Value, data: &Object, index: usize) -> Option<()> {
        if self.own_state_decides_index(current, data, index) {
            return None;
        }
        match self.heap.array(current) {
            Some(array)
                if index
                    .checked_sub(array.origin())
                    .and_then(|slot| array.element_at(slot))
                    .is_some_and(|value| !value.is_deleted()) =>
            {
                None
            }
            Some(_) => Some(()),
            None => {
                self.heap.ordinary_object(current)?;
                Some(())
            }
        }
    }

    /// The present dense element `base[key]` for a non-negative integer key: a data property.
    #[inline(always)]
    pub fn dense_array_element(&self, base: Value, key: Value) -> Option<Value> {
        let index = usize::try_from(key.as_int()?).ok()?;
        let object = self.heap.array(base)?;
        let slot = index.checked_sub(object.origin())?;
        object
            .element_at(slot)
            .filter(|value| !value.is_deleted())
    }
}
