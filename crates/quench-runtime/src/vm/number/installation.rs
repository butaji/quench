//! Number builtins: installation.

use super::*;

impl Vm {
    /// Installs the `Number` constructor, its prototype and their constants in the main realm.
    pub(in crate::vm) fn install_number(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let number = self.native_value(Native::Number);
        self.set_builtin_function_name(number, "Number")?;
        let prototype = self.object();
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((self.realm.globals, Native::Number), prototype);
        self.number_proto = prototype;
        self.set_builtin_value_named(number, "prototype", prototype)?;
        let prototype_key = self.prototype_atom();
        self.set_property_attributes(
            number,
            PropertyKey::string(prototype_key),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.object_data_mut(prototype)
            .expect("primitive prototype")
            .set_boxed_primitive(Value::number(0.0));
        self.set_builtin_value_named(prototype, "constructor", number)?;
        self.install_native_rows(program, prototype, Holder::NumberPrototype)?;
        self.install_native_rows(program, number, Holder::NumberConstructor)?;
        for (name, value) in [
            ("EPSILON", f64::EPSILON),
            ("MAX_SAFE_INTEGER", MAX_SAFE_INTEGER),
            ("MIN_SAFE_INTEGER", -MAX_SAFE_INTEGER),
            ("MAX_VALUE", f64::MAX),
            ("MIN_VALUE", MINIMUM_POSITIVE_SUBNORMAL),
            ("NaN", f64::NAN),
            ("POSITIVE_INFINITY", f64::INFINITY),
            ("NEGATIVE_INFINITY", f64::NEG_INFINITY),
        ] {
            self.set_named_constant(program, number, name, Value::number(value))?;
        }
        self.global(program, "Number", number)?;
        Ok(())
    }

    pub(in crate::vm) fn install_number_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let constructor = self.native_with_realm(Native::Number, global, global);
        self.set_builtin_function_name(constructor, "Number")?;
        let prototype = self
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Number), prototype);
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_key = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_key),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.object_data_mut(prototype)
            .expect("primitive prototype")
            .set_boxed_primitive(Value::number(0.0));
        self.install_realm_native_rows(prototype, Holder::NumberPrototype, global)?;
        self.install_realm_native_rows(constructor, Holder::NumberConstructor, global)?;
        for (name, value) in [
            ("EPSILON", f64::EPSILON),
            ("MAX_SAFE_INTEGER", MAX_SAFE_INTEGER),
            ("MIN_SAFE_INTEGER", -MAX_SAFE_INTEGER),
            ("MAX_VALUE", f64::MAX),
            ("MIN_VALUE", MINIMUM_POSITIVE_SUBNORMAL),
            ("NaN", f64::NAN),
            ("POSITIVE_INFINITY", f64::INFINITY),
            ("NEGATIVE_INFINITY", f64::NEG_INFINITY),
        ] {
            self.set_named_constant(program, constructor, name, Value::number(value))?;
        }
        self.set_builtin_value_named(global, "Number", constructor)?;
        Ok(())
    }
}
