use super::*;

#[quench_macros::ext(IntlDatetimeInstallVm)]
impl Vm {
    fn install_datetime_intrinsics(
        &mut self,
        global: Value,
        object_prototype: Value,
    ) -> Result<(Value, Value), JsError> {
        let constructor = self.native_with_realm(Native::IntlDateTimeFormat, global, global);
        self.core
            .realm
            .intrinsics
            .intl_datetime_format_constructors
            .insert(global, constructor);
        self.set_builtin_function_name(constructor, "DateTimeFormat")?;
        let prototype = self.allocate_object(Self::empty_object(object_prototype));
        self.core
            .realm
            .intrinsics
            .intl_datetime_format_prototypes
            .insert(global, prototype);
        let fallback_symbol =
            self.allocate_symbol(quench_runtime::library_surface::SymbolData::public(Some(
                INTL_LEGACY_CONSTRUCTED_SYMBOL.into(),
            )));
        self.core
            .realm
            .intrinsics
            .intl_datetime_format_fallback_symbols
            .insert(global, fallback_symbol);
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        set_non_writable_property(self, constructor, "prototype");
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.install_builtin_to_string_tag(prototype, "Intl.DateTimeFormat")?;
        Ok((constructor, prototype))
    }

    fn install_datetime_prototype_members(
        &mut self,
        global: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        let getter = self.native_with_realm(Native::IntlDateTimeFormatFormatGetter, global, global);
        self.set_builtin_function_name(getter, "get format")?;
        let format_atom = self.intern_atom("format");
        self.set_builtin_value_named(prototype, "format", getter)?;
        self.set_property_attributes(
            prototype,
            PropertyKey::string(format_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: true,
                getter: Some(getter),
                setter: None,
            },
        );
        let resolved =
            self.native_with_realm(Native::IntlDateTimeFormatResolvedOptions, global, global);
        self.set_builtin_function_name(resolved, "resolvedOptions")?;
        self.set_builtin_value_named(prototype, "resolvedOptions", resolved)?;
        for (name, native) in [
            ("formatToParts", Native::IntlDateTimeFormatFormatToParts),
            ("formatRange", Native::IntlDateTimeFormatFormatRange),
            (
                "formatRangeToParts",
                Native::IntlDateTimeFormatFormatRangeToParts,
            ),
        ] {
            let method = self.native_with_realm(native, global, global);
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        Ok(())
    }

    fn install_datetime_static_members(
        &mut self,
        intl: Value,
        global: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        let supported =
            self.native_with_realm(Native::IntlDateTimeFormatSupportedLocalesOf, global, global);
        self.set_builtin_function_name(supported, "supportedLocalesOf")?;
        self.set_builtin_value_named(constructor, "supportedLocalesOf", supported)?;
        self.set_builtin_value_named(intl, "DateTimeFormat", constructor)
    }
}

fn set_non_writable_property(vm: &mut Vm, object: Value, name: &str) {
    let atom = vm.intern_atom(name);
    vm.set_property_attributes(
        object,
        PropertyKey::string(atom),
        PropertyAttributes {
            writable: false,
            enumerable: false,
            configurable: false,
            accessor: false,
            getter: None,
            setter: None,
        },
    );
}
