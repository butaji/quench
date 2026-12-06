use super::property_key::PropertyKey;
use super::*;

impl Vm {
    pub(super) fn install_boolean(&mut self, p: &ResidualProgram) -> Result<(), JsError> {
        let constructor = self.native_value(Native::Boolean);
        self.install_boolean_for_realm(
            p,
            self.core.realm.globals,
            self.prototypes.object_proto,
            constructor,
        )
    }

    pub(super) fn install_boolean_for_realm(
        &mut self,
        p: &ResidualProgram,
        global: Value,
        object_prototype: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_function_name(constructor, "Boolean")?;
        self.install_boolean_prototype(global, object_prototype, constructor)?;
        self.install_boolean_global(p, global, constructor)
    }

    /// `Boolean.prototype`: a boxed `false` whose `constructor` is the realm's `Boolean`.
    fn install_boolean_prototype(
        &mut self,
        global: Value,
        object_prototype: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        let prototype = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Boolean), prototype);
        self.object_data_mut(prototype)
            .expect("primitive prototype")
            .set_boxed_primitive(Value::FALSE);
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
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
        self.install_realm_native_rows(
            prototype,
            super::native_rows::Holder::BooleanPrototype,
            global,
        )
    }

    /// Binds `Boolean` on the global object of the main realm, or as a writable, configurable
    /// property of another realm's global object.
    fn install_boolean_global(
        &mut self,
        p: &ResidualProgram,
        global: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        if global == self.core.realm.globals {
            self.global(p, "Boolean", constructor)
        } else {
            let atom = self.intern_atom("Boolean");
            self.set_property_with_attributes(
                global,
                atom,
                constructor,
                PropertyAttributes {
                    writable: true,
                    enumerable: false,
                    configurable: true,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            )?;
            Ok(())
        }
    }

    pub(super) fn boolean_prototype_value(&mut self, receiver: Value) -> Option<Value> {
        if receiver.as_bool().is_some() {
            return Some(receiver);
        }
        if let Some(value) = self
            .boxed_primitive_value(receiver)
            .filter(|value| value.as_bool().is_some())
        {
            return Some(value);
        }
        None
    }
}
