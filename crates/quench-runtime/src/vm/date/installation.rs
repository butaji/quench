//! Date builtins: installation.

use super::*;

impl Vm {
    pub(in crate::vm) fn install_date(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let date = self.native_value(Native::Date);
        let prototype = self
            .heap
            .alloc_object(Self::empty_object(self.prototypes.object_proto));
        self.install_date_for_realm(program, self.core.realm.globals, date, prototype)
    }

    pub(in crate::vm) fn install_date_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        constructor: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        self.link_date_constructor(global, constructor, prototype)?;
        self.install_date_prototype_methods(prototype, global)?;
        self.install_realm_native_rows(
            constructor,
            super::super::native_rows::Holder::DateConstructor,
            global,
        )?;
        self.install_date_to_primitive_for_realm(prototype, global)?;
        self.bind_date_global(program, global, constructor)
    }

    /// Names the constructor, registers its prototype for the realm, and links the two.
    fn link_date_constructor(
        &mut self,
        global: Value,
        constructor: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_function_name(constructor, "Date")?;
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Date), prototype);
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
        Ok(())
    }

    /// Installs the prototype's native methods, then the aliases that name them.
    fn install_date_prototype_methods(
        &mut self,
        prototype: Value,
        global: Value,
    ) -> Result<(), JsError> {
        self.install_realm_native_rows(
            prototype,
            super::super::native_rows::Holder::DatePrototype,
            global,
        )?;
        for (alias, original) in DATE_PROTOTYPE_ALIASES {
            let original = self.intern_atom(original);
            let method = self
                .own_property(prototype, original)
                .expect("Date method aliases have installed targets");
            self.set_builtin_value_named(prototype, alias, method)?;
        }
        Ok(())
    }

    /// Installs `Date.prototype[Symbol.toPrimitive]`, where the realm's symbol exists.
    fn install_date_to_primitive_for_realm(
        &mut self,
        prototype: Value,
        global: Value,
    ) -> Result<(), JsError> {
        if let Some(symbol) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::ToPrimitive)
        {
            let method = self.native_with_realm(Native::DateToPrimitive, global, global);
            self.set_builtin_function_name(method, "[Symbol.toPrimitive]")?;
            self.set_symbol_property(prototype, symbol, method)?;
            self.set_property_attributes(
                prototype,
                PropertyKey::symbol(symbol),
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            );
        }
        Ok(())
    }

    /// Binds the constructor as the global `Date` of the realm.
    fn bind_date_global(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        if global == self.core.realm.globals {
            self.global(program, "Date", constructor)
        } else {
            let atom = self.intern_atom("Date");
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
}
