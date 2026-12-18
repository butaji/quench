use super::*;

#[quench_macros::ext(IntlDatetimeInstallVm)]
impl Vm {
    fn install_datetime_intrinsics(
        &mut self,
        global: Value,
        object_prototype: Value,
    ) -> Result<(Value, Value), JsError> {
        let constructor = self.native_in(Native::IntlDateTimeFormat, global, Some(global));
        self.realm.intrinsics.set_intl(
            global,
            IntlIntrinsic::DateTimeFormatConstructor,
            constructor,
        );
        self.set_builtin_function_name(constructor, quench_runtime::static_atom!("DateTimeFormat"))?;
        let prototype = self.allocate_object(Self::empty_object(object_prototype));
        self.realm
            .intrinsics
            .set_intl(global, IntlIntrinsic::DateTimeFormatPrototype, prototype);
        let fallback_symbol = self.allocate_symbol(Some(INTL_LEGACY_CONSTRUCTED_SYMBOL));
        self.realm.intrinsics.set_intl(
            global,
            IntlIntrinsic::DateTimeFormatFallbackSymbol,
            fallback_symbol,
        );
        self.link_frozen_constructor(constructor, prototype)?;
        self.install_builtin_to_string_tag(prototype, "Intl.DateTimeFormat")?;
        Ok((constructor, prototype))
    }

    fn install_datetime_prototype_members(
        &mut self,
        global: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        let getter = self.native_in(Native::IntlDateTimeFormatFormatGetter, global, Some(global));
        self.set_builtin_function_name(getter, quench_runtime::static_atom!("get format"))?;
        let format_atom = self.intern_atom("format");
        self.set_builtin_value_named(prototype, quench_runtime::static_atom!("format"), getter)?;
        self.set_property_attributes(
            prototype,
            PropertyKey::string(format_atom),
            PropertyAttributes::builtin_accessor(Some(getter), None),
        );
        let resolved =
            self.native_in(Native::IntlDateTimeFormatResolvedOptions, global, Some(global));
        self.set_builtin_function_name(resolved, quench_runtime::static_atom!("resolvedOptions"))?;
        self.set_builtin_value_named(prototype, quench_runtime::static_atom!("resolvedOptions"), resolved)?;
        for (name, native) in [
            (quench_runtime::static_atom!("formatToParts"), Native::IntlDateTimeFormatFormatToParts),
            (quench_runtime::static_atom!("formatRange"), Native::IntlDateTimeFormatFormatRange),
            (
                quench_runtime::static_atom!("formatRangeToParts"),
                Native::IntlDateTimeFormatFormatRangeToParts,
            ),
        ] {
            let method = self.native_in(native, global, Some(global));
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
            self.native_in(Native::IntlDateTimeFormatSupportedLocalesOf, global, Some(global));
        self.set_builtin_function_name(supported, quench_runtime::static_atom!("supportedLocalesOf"))?;
        self.set_builtin_value_named(constructor, quench_runtime::static_atom!("supportedLocalesOf"), supported)?;
        self.set_builtin_value_named(intl, quench_runtime::static_atom!("DateTimeFormat"), constructor)
    }
}
