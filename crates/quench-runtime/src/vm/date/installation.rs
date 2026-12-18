//! Date builtins: installation.

use super::*;

impl Vm {
    /// The `Date` constructor and its prototype, built when the global `Date` is first observed
    /// (`Native::DateInitialize`) or a native first needs the prototype
    /// (`Vm::intrinsic_builtin_prototype`).
    pub(in crate::vm) fn install_date(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let date = self.native_value(Native::Date);
        let prototype = self
            .heap
            .alloc_object(Self::empty_object(self.proto.object));
        self.install_date_for_realm(program, self.realm.globals, date, prototype)?;
        self.seal_initialized_intrinsic(date);
        self.seal_initialized_intrinsic(prototype);
        Ok(())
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
        self.install_to_primitive(prototype, Native::DateToPrimitive, Some(global))?;
        self.bind_date_global(program, global, constructor)
    }

    /// Names the constructor, registers its prototype for the realm, and links the two.
    fn link_date_constructor(
        &mut self,
        global: Value,
        constructor: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_function_name(constructor, crate::vm::static_atoms::static_atom!("Date"))?;
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Date), prototype);
        self.link_frozen_constructor(constructor, prototype)?;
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
        for &(alias, original) in DATE_PROTOTYPE_ALIASES {
            let method = self
                .own_property(prototype, original)
                .expect("Date method aliases have installed targets");
            self.set_builtin_value_named(prototype, alias, method)?;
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
        if global == self.realm.globals {
            self.global(program, crate::vm::native_rows::Holder::DateConstructor.global_name(), constructor)
        } else {
            let atom = crate::vm::static_atoms::static_atom!("Date");
            self.set_property_with_attributes(
                global,
                atom,
                constructor,
                PropertyAttributes::BUILTIN,
            )?;
            Ok(())
        }
    }
}
