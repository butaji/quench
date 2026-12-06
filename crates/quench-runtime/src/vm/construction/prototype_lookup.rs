//! Function construction: prototype lookup.

use super::*;

impl Vm {
    /// `Get(constructor, "prototype")` of GetPrototypeFromConstructor: an own data property
    /// read in place (`own_function_prototype_data`), which runs no guest code, and any
    /// other through [[Get]].
    pub fn constructor_prototype_value(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
    ) -> Result<Value, JsError> {
        let prototype_atom = self.prototype_atom();
        match self.own_function_prototype_data(constructor, prototype_atom) {
            Some(prototype) => Ok(prototype),
            None => self.get_property(p, constructor, prototype_atom),
        }
    }

    pub(in crate::vm) fn own_function_prototype_data(
        &self,
        constructor: Value,
        prototype_atom: Atom,
    ) -> Option<Value> {
        debug_assert_eq!(self.known_prototype_atom(), Some(prototype_atom));
        let object = &self.core.heap.function(constructor)?.object;
        let shape = object.shape();
        let key = PropertyKey::string(prototype_atom);
        if self.shape_is_dictionary(shape) {
            return self
                .heap
                .property_get(object, self.prototype_data_slot(constructor, shape, key)?);
        }
        let memo = &self.shape_state.shapes[shape as usize];
        let slot = match memo.prototype_slot() {
            PROTOTYPE_SLOT_UNKNOWN => {
                let slot = self
                    .prototype_data_slot(constructor, shape, key)
                    .map_or(PROTOTYPE_SLOT_NONE, |slot| {
                        u32::try_from(slot).unwrap_or(PROTOTYPE_SLOT_UNKNOWN)
                    });
                if slot == PROTOTYPE_SLOT_UNKNOWN {
                    // A slot past every memo: read it unmemoized.
                    return self
                        .heap
                        .property_get(object, self.prototype_data_slot(constructor, shape, key)?);
                }
                memo.set_prototype_slot(slot);
                slot
            }
            slot => slot,
        };
        if slot == PROTOTYPE_SLOT_NONE {
            return None;
        }
        self.core.heap.property_get(object, slot as usize)
    }

    /// The slot of `constructor`'s own `prototype` data property `key` in its `shape`; `None`
    /// for an accessor or no such property. Out of line and of plain values: a construct the
    /// lane inlines this lookup into passes it no address of its stack.
    #[inline(never)]
    pub(super) fn prototype_data_slot(
        &self,
        constructor: Value,
        shape: u32,
        key: PropertyKey,
    ) -> Option<usize> {
        self.property_attributes(constructor, key)
            .filter(|attributes| !attributes.accessor)
            .and_then(|_| self.property_shape_slot(shape, key))
    }

    /// `constructor`'s own shape and the slot of its own data `prototype` there, for a shape
    /// that fixes both (not a dictionary) once `own_function_prototype_data` has found it.
    pub fn function_prototype_layout(&self, constructor: Value) -> Option<(u32, usize)> {
        let shape = self.core.heap.function(constructor)?.object.shape();
        if self.shape_is_dictionary(shape) {
            return None;
        }
        // A shape whose `prototype` slot is not yet memoized learns it here, as the first
        // construction of the shape would (`own_function_prototype_data`), so a plain function's
        // first plan is recorded as a class's is.
        if self.shape_state.shapes[shape as usize].prototype_slot() == PROTOTYPE_SLOT_UNKNOWN
            && let Some(prototype_atom) = self.known_prototype_atom()
        {
            let _ = self.own_function_prototype_data(constructor, prototype_atom);
        }
        match self.shape_state.shapes[shape as usize].prototype_slot() {
            PROTOTYPE_SLOT_UNKNOWN | PROTOTYPE_SLOT_NONE => None,
            slot => Some((shape, slot as usize)),
        }
    }

    pub(super) fn prototype_from_constructor(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
    ) -> Result<Value, JsError> {
        let prototype_atom = self.prototype_atom();
        let prototype = match self.own_function_prototype_data(constructor, prototype_atom) {
            Some(prototype) => prototype,
            None => self.get_property(p, constructor, prototype_atom)?,
        };
        if self.object_data(prototype).is_some() {
            return Ok(prototype);
        }
        let has_function_realm = self.is_function(constructor)
            || matches!(self.core.heap.get(constructor), Some(Cell::Proxy { .. }));
        let realm = if has_function_realm {
            self.function_realm(p, constructor)?
        } else {
            return Ok(self.prototypes.object_proto);
        };
        Ok(self.realm_object_prototype(realm))
    }

    /// GetPrototypeFromConstructor (ECMA-262 10.1.14): `new_target`'s `prototype` where it is an
    /// object, else `intrinsic` of `new_target`'s function realm (each constructor's own default
    /// prototype for that realm). The one copy of the steps every builtin constructor runs.
    pub(in crate::vm) fn prototype_from_new_target(
        &mut self,
        p: &ResidualProgram,
        new_target: Value,
        intrinsic: impl FnOnce(&mut Self, &ResidualProgram, Value) -> Result<Value, JsError>,
    ) -> Result<Value, JsError> {
        let prototype = self.constructor_prototype_value(p, new_target)?;
        if self.object_data(prototype).is_some() {
            return Ok(prototype);
        }
        let realm = self.function_realm(p, new_target)?;
        intrinsic(self, p, realm)
    }

    pub(in crate::vm) fn regexp_prototype_from_new_target(
        &mut self,
        p: &ResidualProgram,
        new_target: Value,
    ) -> Result<Value, JsError> {
        self.prototype_from_new_target(p, new_target, |vm, _, realm| {
            Ok(vm
                .realm
                .intrinsics
                .regexp_intrinsics
                .get(&realm)
                .map(|intrinsics| intrinsics.prototype)
                .unwrap_or(vm.prototypes.regexp_proto))
        })
    }

    pub(in crate::vm) fn set_constructed_prototype(
        &mut self,
        p: &ResidualProgram,
        result: Value,
        new_target: Value,
        native: Native,
    ) -> Result<Value, JsError> {
        let Some(current) = self.object_data(result).map(Object::proto) else {
            return Ok(result);
        };
        // GetPrototypeFromConstructor reading an own data `prototype` runs no guest code, and
        // [[SetPrototypeOf]] to the prototype the object already has changes nothing. A
        // DataView still checks its buffer afterwards.
        if native != Native::DataView
            && let Some(prototype_atom) = self.known_prototype_atom()
            && self.own_function_prototype_data(new_target, prototype_atom) == Some(current)
        {
            return Ok(result);
        }
        let result_root = self.core.heap.root(result);
        let target_root = self.core.heap.root(new_target);
        let outcome = self
            .set_constructed_prototype_rooted(p, result_root, target_root, native)
            .map(|()| {
                self.core
                    .heap
                    .root_value(result_root)
                    .expect("constructed object root remains live")
            });
        self.core.heap.release_root(target_root);
        self.core.heap.release_root(result_root);
        outcome
    }

    pub(super) fn set_constructed_prototype_rooted(
        &mut self,
        p: &ResidualProgram,
        result_root: crate::heap::RootId,
        target_root: crate::heap::RootId,
        native: Native,
    ) -> Result<(), JsError> {
        let new_target = self.core.heap.root_value(target_root).unwrap();
        let Some(prototype) = self.native_constructor_prototype(p, new_target, native)? else {
            return Ok(());
        };
        let result = self
            .heap
            .root_value(result_root)
            .expect("constructed object root remains live");
        self.object_set_prototype_of(p, result, prototype)?;
        if native == Native::DataView
            && let Some((buffer, offset, length)) = self.data_view_view(result)
        {
            if self.array_buffer_detached(buffer) {
                return Err(self.type_error(p, "Cannot use a detached ArrayBuffer".into()));
            }
            if self.array_buffer_out_of_bounds(buffer, offset, length) {
                return Err(self.range_error(p, "Invalid DataView byte length".into()));
            }
        }
        Ok(())
    }
}
