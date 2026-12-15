//! Array builtins: species lookup.

use crate::code_dependencies::IntactFuse;
use crate::vm::cache_dependents::{ClearOnRetire, hold_fuse};
use super::*;
use quench_edge::ShapeId;

impl Vm {
    /// Whether ArraySpeciesCreate of the array `array` provably makes a plain array of this
    /// realm: its `constructor` is an own data property, or this realm's `Array.prototype`
    /// holds it as one (`own_plain_data`), with the value `undefined` or this realm's
    /// `%Array%`, whose `@@species` getter is intrinsic. The reads observe nothing.
    pub(super) fn array_species_is_intrinsic(&self, array: Value) -> bool {
        let atom = self.atom.runtime.constructor;
        if self.heap.array(array).is_none() {
            return false;
        }
        // A constructor read from `Array.prototype` is the realm's `Array` while the
        // `ArrayConstructor` proof holds, which proves the callee without a native identity check.
        let (constructor, intrinsic) = match self.own_plain_data(array, atom) {
            Some(Some(constructor)) => (constructor, false),
            Some(None) => {
                let prototype = self.array_prototype_for_realm(self.realm.globals);
                if self.object_data(array).map(Object::proto) != Some(prototype) {
                    return false;
                }
                match self.own_plain_data(prototype, atom) {
                    Some(Some(constructor)) => (
                        constructor,
                        self.heap
                            .dependencies()
                            .fuses()
                            .intact(IntactFuse::ArrayConstructor, prototype)
                            == Some(true),
                    ),
                    _ => return false,
                }
            }
            None => return false,
        };
        constructor.is_undefined()
            || ((intrinsic || self.is_intrinsic_array_function(constructor))
                && self.has_intrinsic_species_getter(constructor))
    }

    /// Whether `value` is this realm's `Array` function, by its native identity.
    fn is_intrinsic_array_function(&self, value: Value) -> bool {
        matches!(
            self.heap.function(value),
            Some(record)
                if record.kind() == FunctionKind::Native(Native::Array)
                    && self.record_realm(record) == self.realm.globals
        )
    }

    pub(in crate::vm) fn array_species_create(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        length: usize,
    ) -> Result<Value, JsError> {
        if self.array_species_is_array_create(source) {
            return self.array_create(p, length);
        }
        let constructor = self.array_species_constructor(p, source)?;
        // `new Array(length)` of this realm is ArrayCreate: Array.prototype is fixed.
        if constructor.is_undefined() || self.is_intrinsic_array_function(constructor) {
            return self.array_create(p, length);
        }
        if !self.is_constructable(constructor) {
            return Err(self.expected_error(p, Expected::ArraySpeciesIsNotAConstructor));
        }
        self.construct_value(p, constructor, &[Value::number(length as f64)])
    }

    /// The constructor ArraySpeciesCreate reads from `source`: its `constructor` when it is an
    /// array, then its `@@species` when that is an object; a foreign realm's `Array` and a null
    /// species both read as undefined.
    fn array_species_constructor(
        &mut self,
        p: &ResidualProgram,
        source: Value,
    ) -> Result<Value, JsError> {
        let mut constructor = if self.is_array(p, source)? {
            // An array's `constructor` is a data property of its chain where none runs guest code
            // (`plain_property_lookup`); a Proxy or an accessor takes the general read.
            let key = PropertyKey::string(self.atom.runtime.constructor);
            match self.plain_property_lookup(source, key) {
                Some(found) => found.unwrap_or(Value::UNDEFINED),
                None => self.get_property(p, source, self.atom.runtime.constructor)?,
            }
        } else {
            Value::UNDEFINED
        };
        let constructor_is_foreign_intrinsic_array = matches!(
            self.heap.function(constructor),
            Some(record)
                if record.kind() == FunctionKind::Native(Native::Array)
                    && self.record_realm(record) != self.realm.globals
        );
        if constructor_is_foreign_intrinsic_array {
            constructor = Value::UNDEFINED;
        }
        if self.is_object_like(constructor) {
            constructor = self.species_of(p, constructor)?;
            if constructor.is_null() {
                constructor = Value::UNDEFINED;
            }
        }
        Ok(constructor)
    }

    /// Whether ArraySpeciesCreate of `source` is this realm's ArrayCreate with every Get on the
    /// way reading a data property or the intrinsic getter: an ordinary Array with no own
    /// `constructor` whose prototype is this realm's `Array.prototype`, which holds the realm's
    /// `Array` as its `constructor` (`IntactFuse::ArrayConstructor`), whose `@@species` is the
    /// intrinsic getter (`IntactFuse::ArraySpecies`). Past the first call for a shape, one
    /// recorded proof: the fuses it rests on retire it at their pop.
    pub(in crate::vm) fn array_species_is_array_create(&mut self, source: Value) -> bool {
        let prototype = self.array_prototype_for_realm(self.realm.globals);
        let Some(array) = self.heap.array(source) else {
            return false;
        };
        if array.is_arguments_object(self.heap.extras_arena()) || array.has_side_descriptors(self.heap.extras_arena()) || array.proto() != prototype
        {
            return false;
        }
        let shape = array.shape();
        let proved = self
            .proof
            .array_species
            .borrow()
            .as_ref()
            .is_some_and(|proof| {
                proof.shape == shape && proof.prototype == prototype && proof.constructor.is_some()
            });
        proved || self.array_species_is_array_create_slow(shape, prototype)
    }

    /// `array_species_is_array_create` past its recorded proof: the shape's lack of an own
    /// `constructor`, then both fuses, proved where unproved, and the proof recorded.
    #[inline(never)]
    pub(super) fn array_species_is_array_create_slow(
        &mut self,
        shape: ShapeId,
        prototype: Value,
    ) -> bool {
        let proved = self
            .proof
            .array_species
            .borrow()
            .as_ref()
            .is_some_and(|proof| proof.shape == shape && proof.prototype == prototype);
        if !proved && !self.array_shape_lacks_constructor(shape, prototype) {
            return false;
        }
        let Some(constructor) = self.intact_array_constructor(prototype) else {
            return false;
        };
        if !self.fuse_intact_at(IntactFuse::ArraySpecies, constructor) {
            return false;
        }
        // The proof rests on both fuses: a pop of either retires it (`hold_fuse`).
        let dependent = ClearOnRetire::clearing(&self.proof.array_species, |slot| {
            slot.take();
        });
        let held = hold_fuse(&dependent, IntactFuse::ArrayConstructor)
            && hold_fuse(&dependent, IntactFuse::ArraySpecies);
        if !held {
            return false;
        }
        let mut slot = self.proof.array_species.borrow_mut();
        if let Some(proof) = slot
            .as_mut()
            .filter(|proof| proof.shape == shape && proof.prototype == prototype)
        {
            proof.constructor = Some((constructor, dependent));
        }
        true
    }

    /// `prototype.constructor` while the `ArrayConstructor` fuse proves it intact there, read
    /// at the slot the proof holds.
    fn intact_array_constructor(&mut self, prototype: Value) -> Option<Value> {
        if !self.fuse_intact_at(IntactFuse::ArrayConstructor, prototype) {
            return None;
        }
        let slot = self
            .heap
            .dependencies()
            .fuses()
            .slot(IntactFuse::ArrayConstructor)?;
        self.object_data(prototype)
            .and_then(|data| self.heap.property_get(data, slot))
    }

    /// Whether array shape `shape` has no own `constructor`, remembered for a shape that keeps
    /// its properties (no dictionary).
    #[cold]
    #[inline(never)]
    pub(super) fn array_shape_lacks_constructor(&mut self, shape: ShapeId, prototype: Value) -> bool {
        let lacks = self
            .property_shape_slot(shape, PropertyKey::string(self.atom.runtime.constructor))
            .is_none();
        if lacks && !self.shape_is_dictionary(shape) {
            *self.proof.array_species.borrow_mut() = Some(ArraySpeciesProof {
                shape,
                prototype,
                constructor: None,
            });
        }
        lacks
    }
}
