//! Number builtins: installation.

use super::*;
use crate::vm::meta_hooks::PrimitiveCell;

impl Vm {
    /// Installs the `Number` constructor, its prototype and their constants in the main realm.
    pub(in crate::vm) fn install_number(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let number = self.named_native_in(Native::Number, Value::NULL, None, crate::vm::static_atoms::static_atom!("Number"))?;
        let parent = self.realm_object_prototype(self.realm.globals);
        let prototype = self.new_method_object(parent, Holder::NumberPrototype, Some(number))?;
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((self.realm.globals, Native::Number), prototype);
        self.set_primitive_prototype(PrimitiveCell::Number, prototype);
        self.set_builtin_value_named(number, crate::vm::static_atoms::static_atom!("prototype"), prototype)?;
        self.hide_prototype_property(number);
        self.heap
            .set_fresh_boxed_primitive(prototype, Value::number(0.0))
            .expect("primitive prototype");
        self.install_native_rows(program, number, Holder::NumberConstructor)?;
        self.install_number_constants(program, number)?;
        self.global(program, crate::vm::native_rows::Holder::NumberConstructor.global_name(), number)?;
        Ok(())
    }

    pub(in crate::vm) fn install_number_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let constructor = self.named_native_in(Native::Number, global, Some(global), crate::vm::static_atoms::static_atom!("Number"))?;
        let prototype = self.heap.alloc_object(Self::empty_object(object_prototype));
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Number), prototype);
        self.set_builtin_value_named(constructor, crate::vm::static_atoms::static_atom!("prototype"), prototype)?;
        self.hide_prototype_property(constructor);
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("constructor"), constructor)?;
        self.heap
            .set_fresh_boxed_primitive(prototype, Value::number(0.0))
            .expect("primitive prototype");
        self.install_realm_native_rows(prototype, Holder::NumberPrototype, global)?;
        self.install_realm_native_rows(constructor, Holder::NumberConstructor, global)?;
        self.install_number_constants(program, constructor)?;
        self.set_builtin_value_named(global, crate::vm::static_atoms::static_atom!("Number"), constructor)?;
        Ok(())
    }

    /// Makes the `prototype` property of a Number constructor read-only, non-enumerable and non-configurable.
    fn hide_prototype_property(&mut self, owner: Value) {
        let prototype_key = self.prototype_atom();
        self.set_property_attributes(
            owner,
            PropertyKey::string(prototype_key),
            PropertyAttributes::FROZEN,
        );
    }

    /// Defines the numeric constants (`EPSILON`, `MAX_VALUE`, ...) on the Number `constructor`.
    fn install_number_constants(
        &mut self,
        program: &ResidualProgram,
        constructor: Value,
    ) -> Result<(), JsError> {
        for (name, value) in [
            (crate::vm::static_atoms::static_atom!("EPSILON"), f64::EPSILON),
            (crate::vm::static_atoms::static_atom!("MAX_SAFE_INTEGER"), MAX_SAFE_INTEGER),
            (crate::vm::static_atoms::static_atom!("MIN_SAFE_INTEGER"), -MAX_SAFE_INTEGER),
            (crate::vm::static_atoms::static_atom!("MAX_VALUE"), f64::MAX),
            (crate::vm::static_atoms::static_atom!("MIN_VALUE"), MINIMUM_POSITIVE_SUBNORMAL),
            (crate::vm::static_atoms::static_atom!("NaN"), f64::NAN),
            (crate::vm::static_atoms::static_atom!("POSITIVE_INFINITY"), f64::INFINITY),
            (crate::vm::static_atoms::static_atom!("NEGATIVE_INFINITY"), f64::NEG_INFINITY),
        ] {
            self.set_named_constant(program, constructor, name, Value::number(value))?;
        }
        Ok(())
    }
}
