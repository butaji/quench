//! Vm object get: species diagnostics.

use super::*;

impl Vm {
    /// `constructor[@@species]`. Every intrinsic `get [Symbol.species]` returns its receiver
    /// and observes nothing, so an own accessor that still holds one answers without a call
    /// (`has_intrinsic_species_getter`).
    pub(in crate::vm) fn species_of(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
    ) -> Result<Value, JsError> {
        let Some(species) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::Species)
        else {
            return Ok(Value::UNDEFINED);
        };
        if self.has_intrinsic_species_getter(constructor) {
            Ok(constructor)
        } else {
            self.get_index(p, constructor, species)
        }
    }

    /// Whether `constructor`'s own `@@species` is an accessor whose getter is an intrinsic
    /// `get [Symbol.species]`, which returns its receiver and observes nothing. A proof for
    /// the constructor's shape (`SpeciesSlotProof`) names the slot holding the getter, so a
    /// repeated check reads that slot alone.
    pub(in crate::vm) fn has_intrinsic_species_getter(&self, constructor: Value) -> bool {
        let Some(data) = self.object_data(constructor) else {
            return false;
        };
        // The proof is of the constructor's own non-dictionary shape alone, which fixes the
        // slot: no prototype is read, so no prototype's change can stale it.
        let shape = data.shape();
        let getter = match self.shape_proofs.species_slot_proof.get() {
            Some(proof) if proof.shape == shape => self.core.heap.property_get(data, proof.slot),
            _ => self.prove_species_slot(constructor, shape),
        };
        getter.is_some_and(|getter| {
            matches!(
                self.core.heap.function(getter),
                Some(FunctionRecord {
                    kind: FunctionKind::Native(native),
                    ..
                }) if native.is_intrinsic_species_getter()
            )
        })
    }

    /// `has_intrinsic_species_getter` past its proof: the getter of `constructor`'s own
    /// `@@species` accessor, recording its slot when the shape alone says the slot holds the
    /// getter (`ShapeAttributes::slot_getter` on a non-dictionary shape).
    #[cold]
    #[inline(never)]
    pub(super) fn prove_species_slot(&self, constructor: Value, shape: u32) -> Option<Value> {
        let key = PropertyKey::symbol(
            self.atom_state
                .well_known_symbols
                .get(WellKnownSymbol::Species)?,
        );
        if let Some(slot) = self.property_shape_slot(shape, key)
            && !self.shape_is_dictionary(shape)
            && self
                .shape_slot_attributes(shape, slot)
                .is_some_and(ShapeAttributes::slot_getter)
        {
            self.shape_proofs
                .species_slot_proof
                .set(Some(SpeciesSlotProof { shape, slot }));
        }
        self.property_attributes(constructor, key)
            .and_then(|attributes| attributes.getter.filter(|_| attributes.accessor))
    }

    pub(in crate::vm) fn diagnostic_own_property(
        &self,
        object: Value,
        key: PropertyKey,
    ) -> DiagnosticProperty {
        if self.default_function_name_info(object, key)
            || self.proxy_parts(object).is_some()
            || self
                .property_attributes(object, key)
                .is_some_and(|attributes| attributes.accessor)
        {
            return DiagnosticProperty::Blocked;
        }
        let value = match key {
            PropertyKey::String(atom) => self.own_property(object, atom),
            PropertyKey::Symbol(symbol) => self.symbol_property(object, symbol),
            PropertyKey::Private(..) => return DiagnosticProperty::Blocked,
        };
        value.map_or(DiagnosticProperty::Absent, DiagnosticProperty::Data)
    }

    /// Inspect data properties for diagnostics without invoking accessors or Proxy traps.
    pub(in crate::vm) fn diagnostic_data_property(
        &self,
        mut object: Value,
        key: PropertyKey,
    ) -> Option<Value> {
        loop {
            let data = self.object_data(object)?;
            match self.diagnostic_own_property(object, key) {
                DiagnosticProperty::Data(value) => return Some(value),
                DiagnosticProperty::Blocked => return None,
                DiagnosticProperty::Absent => {}
            }
            object = data.proto();
            if object.is_null() {
                return None;
            }
        }
    }

    pub(in crate::vm) fn nullish_property_error(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        property: Option<&str>,
    ) -> JsError {
        let kind = if object.is_null() {
            "null"
        } else {
            "undefined"
        };
        let message = match property {
            Some(property) => format!("Cannot read properties of {kind} (reading '{property}')"),
            None => format!("Cannot read properties of {kind}"),
        };
        self.type_error(p, message)
    }

    pub(in crate::vm) fn module_binding_value(&self, object: Value, atom: Atom) -> Option<Value> {
        let (program, slot) = self.object_data(object)?.module_binding(atom)?;
        if let Some(value) =
            self.module_import_value(program, super::super::ROOT_FUNCTION_ID, usize::from(slot))
        {
            return Some(value);
        }
        let environment = self.program_state.programs.module_environment(program)?;
        self.core.heap.environment_slot(environment, slot as usize)
    }

    pub(in crate::vm) fn module_namespace_value(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
    ) -> Result<Option<Value>, JsError> {
        let value = self
            .module_binding_value(object, atom)
            .or_else(|| self.own_property(object, atom));
        let value = match value {
            Some(value) => Some(self.resolve_pending_binding(p, value)?),
            None => None,
        };
        if value.is_some_and(Value::is_deleted) {
            return Err(self.uninitialized_binding_error(p, atom));
        }
        Ok(value)
    }

    /// Where a named read of a boolean or number receiver looks (its primitive prototype),
    /// or the builtin method it answers with directly; any other receiver is its own holder.
    pub(super) fn primitive_read_holder(
        &mut self,
        object: Value,
        atom: Atom,
    ) -> ControlFlow<Value, Value> {
        let builtin = if object.as_bool().is_some() {
            match self.atom_name(atom) {
                "toString" => Native::BooleanToString,
                "valueOf" => Native::BooleanValueOf,
                _ => {
                    return ControlFlow::Continue(
                        self.primitive_prototype(object)
                            .unwrap_or(self.prototypes.object_proto),
                    );
                }
            }
        } else if object.as_number().is_some() {
            let prototype = self
                .primitive_prototype(object)
                .unwrap_or(self.prototypes.object_proto);
            match atom {
                _ if atom == self.atom_state.runtime_atoms.to_string => Native::NumberString,
                _ if atom == self.atom_state.to_fixed_atom => Native::NumberFixed,
                _ if atom == self.atom_state.to_precision_atom => Native::NumberPrecision,
                _ => return ControlFlow::Continue(prototype),
            }
        } else {
            return ControlFlow::Continue(object);
        };
        let prototype = self
            .primitive_prototype(object)
            .unwrap_or(self.prototypes.object_proto);
        match self.own_property(prototype, atom) {
            Some(_) => ControlFlow::Continue(prototype),
            None => ControlFlow::Break(self.native_value(builtin)),
        }
    }
}
