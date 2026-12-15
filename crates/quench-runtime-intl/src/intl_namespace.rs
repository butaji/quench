use crate::intl_number::intl_slot_string;
use crate::intl_prelude::*;
use crate::option_read::get_option;
use quench_intl::LocaleMatcher;

mod likely;
#[quench_macros::test_visible]
pub(crate) mod locale_object;
pub(crate) mod tags;

pub(crate) use locale_object::IntlNamespaceLocaleVm;

const INTL_LOCALE_SLOT: &str = "\0quench:intl-locale";

/// One value of a `plain_object_from_rows` row.
pub(crate) enum OptionValue {
    Str(String),
    Num(f64),
    Bool(bool),
    /// An already allocated value.
    Val(Value),
    /// A key set to `undefined`.
    Undef,
    /// A key the object does not get.
    Absent,
}

const LOCALE_METHODS: &[(&str, Native)] = &[
    ("toString", Native::IntlLocaleToString),
    ("maximize", Native::IntlLocaleMaximize),
    ("minimize", Native::IntlLocaleMinimize),
    ("getCalendars", Native::IntlLocaleGetCalendars),
    ("getCollations", Native::IntlLocaleGetCollations),
    ("getHourCycles", Native::IntlLocaleGetHourCycles),
    ("getNumberingSystems", Native::IntlLocaleGetNumberingSystems),
    ("getTimeZones", Native::IntlLocaleGetTimeZones),
    ("getTextInfo", Native::IntlLocaleGetTextInfo),
    ("getWeekInfo", Native::IntlLocaleGetWeekInfo),
];

const LOCALE_GETTERS: &[(&str, Native)] = &[
    ("baseName", Native::IntlLocaleBaseNameGetter),
    ("language", Native::IntlLocaleLanguageGetter),
    ("script", Native::IntlLocaleScriptGetter),
    ("region", Native::IntlLocaleRegionGetter),
    ("variants", Native::IntlLocaleVariantsGetter),
    ("calendar", Native::IntlLocaleCalendarGetter),
    ("collation", Native::IntlLocaleCollationGetter),
    ("hourCycle", Native::IntlLocaleHourCycleGetter),
    ("caseFirst", Native::IntlLocaleCaseFirstGetter),
    ("firstDayOfWeek", Native::IntlLocaleFirstDayOfWeekGetter),
    ("numberingSystem", Native::IntlLocaleNumberingSystemGetter),
    ("numeric", Native::IntlLocaleNumericGetter),
];

#[quench_macros::ext(IntlNamespaceVm)]
impl Vm {
    pub(super) fn install_intl_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let intl = self.install_intl_intrinsics(program, global, object_prototype)?;
        self.set_builtin_value_named(global, "Intl", intl)
    }

    /// Makes `global`'s Intl namespace and the constructor intrinsics its natives build from,
    /// without binding `Intl` on the global.
    fn install_intl_intrinsics(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<Value, JsError> {
        let intl = self.allocate_object(Self::empty_object(object_prototype));
        self.install_intl_namespace_for_realm(program, intl, global, object_prototype)?;
        self.install_number_format_for_realm(intl, global, object_prototype)?;
        self.install_intl_collator_for_realm(program, intl, global, object_prototype)?;
        self.install_intl_plural_rules_for_realm(intl, global, object_prototype)?;
        self.install_intl_date_time_format_for_realm(intl, global, object_prototype)?;
        self.install_intl_display_names_for_realm(program, intl, global, object_prototype)?;
        self.install_intl_duration_format_for_realm(intl, global, object_prototype)?;
        self.install_intl_list_format_for_realm(intl, global, object_prototype)?;
        self.install_intl_segmenter_for_realm(intl, global, object_prototype)?;
        Ok(intl)
    }

    fn install_number_format_for_realm(
        &mut self,
        intl: Value,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let constructor = self.native_with_realm(Native::IntlNumberFormat, global, global);
        self.realm.intrinsics.set_intl(
            global,
            IntlIntrinsic::NumberFormatConstructor,
            constructor,
        );
        self.set_builtin_function_name(constructor, "NumberFormat")?;
        let prototype = self.allocate_object(Self::empty_object(object_prototype));
        self.realm.intrinsics.set_intl(
            global,
            IntlIntrinsic::NumberFormatPrototype,
            prototype,
        );
        let fallback_symbol = self.allocate_symbol(Some("IntlLegacyConstructedSymbol"));
        self.realm.intrinsics.set_intl(
            global,
            IntlIntrinsic::NumberFormatFallbackSymbol,
            fallback_symbol,
        );
        self.link_frozen_constructor(constructor, prototype)?;
        self.install_builtin_to_string_tag(prototype, "Intl.NumberFormat")?;
        self.install_number_format_methods(global, prototype)?;
        self.set_builtin_value_named(intl, "NumberFormat", constructor)?;
        let supported =
            self.native_with_realm(Native::IntlNumberFormatSupportedLocalesOf, global, global);
        self.set_builtin_function_name(supported, "supportedLocalesOf")?;
        self.set_builtin_value_named(constructor, "supportedLocalesOf", supported)
    }

    fn install_number_format_getter(
        &mut self,
        global: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        let format_getter =
            self.native_with_realm(Native::IntlNumberFormatFormatGetter, global, global);
        self.set_builtin_function_name(format_getter, "get format")?;
        let format_atom = self.intern_atom("format");
        self.set_builtin_value_named(prototype, "format", format_getter)?;
        self.set_property_attributes(
            prototype,
            PropertyKey::string(format_atom),
            PropertyAttributes::builtin_accessor(Some(format_getter), None),
        );
        Ok(())
    }

    fn install_number_format_methods(
        &mut self,
        global: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        let resolved_options =
            self.native_with_realm(Native::IntlNumberFormatResolvedOptions, global, global);
        self.set_builtin_function_name(resolved_options, "resolvedOptions")?;
        self.set_builtin_value_named(prototype, "resolvedOptions", resolved_options)?;
        self.install_number_format_getter(global, prototype)?;
        let format_to_parts =
            self.native_with_realm(Native::IntlNumberFormatFormatToParts, global, global);
        self.set_builtin_function_name(format_to_parts, "formatToParts")?;
        self.set_builtin_value_named(prototype, "formatToParts", format_to_parts)?;
        for (name, native) in [
            ("formatRange", Native::IntlNumberFormatFormatRange),
            (
                "formatRangeToParts",
                Native::IntlNumberFormatFormatRangeToParts,
            ),
        ] {
            let method = self.native_with_realm(native, global, global);
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        Ok(())
    }

    /// Makes the current realm's Intl intrinsics exist before a `toLocaleString` native builds
    /// from them, since such a native runs without observing the global `Intl`. The Intl group
    /// materializes while its global property is still pending. When script has removed or
    /// replaced that property first, the group is unreachable, so the intrinsics are built
    /// without binding `Intl`.
    pub(super) fn ensure_intl_intrinsics(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let global = self.realm.globals;
        if self
            .realm
            .intrinsics
            .intl(global, IntlIntrinsic::NumberFormatConstructor)
            .is_some()
        {
            return Ok(());
        }
        let atom = self.intern_atom("Intl");
        self.materialize_lazy_data_property(program, global, PropertyKey::string(atom))?;
        if self
            .realm
            .intrinsics
            .intl(global, IntlIntrinsic::NumberFormatConstructor)
            .is_some()
        {
            return Ok(());
        }
        let object_prototype = self.proto.object;
        self.install_intl_intrinsics(program, global, object_prototype)
            .map(|_| ())
    }

    /// `ensure_intl_intrinsics` for `realm`'s group, run with `realm` as the active realm, so a
    /// lazy group materializes in the realm that owns it.
    pub(super) fn ensure_realm_intl_intrinsics(
        &mut self,
        program: &ResidualProgram,
        realm: Value,
    ) -> Result<(), JsError> {
        let previous = self.switch_realm_global(realm);
        let result = self.ensure_intl_intrinsics(program);
        self.switch_realm_global(previous);
        result
    }

    pub(super) fn install_intl_namespace_for_realm(
        &mut self,
        _program: &ResidualProgram,
        intl: Value,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let get_canonical_locales =
            self.native_with_realm(Native::IntlGetCanonicalLocales, global, global);
        self.install_builtin_static_function(intl, "getCanonicalLocales", get_canonical_locales)?;

        let supported_values =
            self.native_with_realm(Native::IntlSupportedValuesOf, global, global);
        self.install_builtin_static_function(intl, "supportedValuesOf", supported_values)?;
        self.install_builtin_to_string_tag(intl, "Intl")?;
        self.install_intl_relative_time_format_for_realm(intl, global, object_prototype)?;
        self.install_intl_locale_for_realm(intl, global, object_prototype)
    }

    fn install_intl_locale_for_realm(
        &mut self,
        intl: Value,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let locale = self.native_with_realm(Native::IntlLocale, global, global);
        let prototype = self.allocate_object(Self::empty_object(object_prototype));
        self.realm
            .intrinsics
            .set_intl(global, IntlIntrinsic::LocalePrototype, prototype);
        self.set_builtin_function_name(locale, "Locale")?;
        self.link_frozen_constructor(locale, prototype)?;
        self.install_builtin_to_string_tag(prototype, "Intl.Locale")?;
        for &(name, native) in LOCALE_METHODS {
            let method = self.native_with_realm(native, global, global);
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        for &(name, native) in LOCALE_GETTERS {
            let getter = self.native_with_realm(native, global, global);
            self.set_builtin_function_name(getter, &format!("get {name}"))?;
            self.set_builtin_value_named(prototype, name, getter)?;
            let atom = self.intern_atom(name);
            self.set_property_attributes(
                prototype,
                PropertyKey::string(atom),
                PropertyAttributes::builtin_accessor(Some(getter), None),
            );
        }
        self.set_builtin_value_named(intl, "Locale", locale)
    }

    fn install_builtin_static_function(
        &mut self,
        object: Value,
        name: &str,
        function: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_function_name(function, name)?;
        self.set_builtin_value_named(object, name, function)
    }

    pub(super) fn intl_get_canonical_locales(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let locales = self.canonical_locale_list(p, args.first().copied())?;
        Ok(self.string_array(locales))
    }

    pub(super) fn intl_instance_prototype(
        &mut self,
        p: &ResidualProgram,
        new_target: Value,
        constructor: Native,
    ) -> Result<Value, JsError> {
        let atom = self.prototype_atom();
        let prototype = self.get_property(p, new_target, atom)?;
        if self.is_object_like(prototype) {
            return Ok(prototype);
        }
        let realm = self.function_realm(p, new_target)?;
        // The realm's Intl group may still be lazy, in which case its prototypes do not exist
        // yet: build them in that realm before reading the table, since the table has no entry
        // for it until then.
        self.ensure_realm_intl_intrinsics(p, realm)?;
        let fallback = self.realm_object_prototype(realm);
        let prototype_slot = Self::intl_constructor_prototype(constructor)
            .ok_or_else(|| JsError("invalid Intl constructor prototype request".into()))?;
        Ok(self.realm.intrinsics.intl(realm, prototype_slot).unwrap_or(fallback))
    }

    /// The frame every Intl constructor shares: `args` and `new_target` stay rooted while the
    /// instance's prototype is read, then `build` runs with that prototype rooted.
    pub(super) fn construct_intl_instance(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
        constructor: Native,
        build: impl FnOnce(&mut Self, Value) -> Result<Value, JsError>,
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied().chain([new_target]), |vm| {
            let prototype = vm.intl_instance_prototype(p, new_target, constructor)?;
            vm.with_call_roots([prototype], |vm| build(vm, prototype))
        })
    }

    pub(super) fn get_options_object(
        &mut self,
        p: &ResidualProgram,
        options: Option<Value>,
    ) -> Result<Value, JsError> {
        match options.filter(|value| !value.is_undefined()) {
            None => Ok(self.allocate_object(Self::empty_object(Value::NULL))),
            Some(value) if self.is_object_like(value) => Ok(value),
            Some(_) => Err(self.type_error(p, "options must be an object".into())),
        }
    }

    pub(super) fn intl_supported_locales_of(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        locale_supported: fn(&str) -> bool,
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied(), |vm| {
            let mut locales = vm.canonical_locale_list(p, args.first().copied())?;
            if let Some(options) = args.get(1).copied().filter(|value| !value.is_undefined()) {
                if options.is_null() {
                    return Err(vm.type_error(p, "options must not be null".into()));
                }
                let options = vm.box_object(options)?;
                vm.with_call_roots([options], |vm| {
                    get_option::<LocaleMatcher>(vm, p, options, "localeMatcher")?;
                    Ok(())
                })?;
            }
            locales.retain(|locale| locale_supported(locale));
            Ok(vm.string_array(locales))
        })
    }

    fn string_array(&mut self, values: Vec<String>) -> Value {
        let elements = values
            .into_iter()
            .map(|value| self.allocate_string(value.into()))
            .collect::<Vec<_>>();
        let prototype = self.array_prototype_for_realm(self.realm.globals);
        self.allocate_array_of(prototype, &elements)
    }

    /// A plain object holding `rows` in order. A key whose row is `Absent` is not created.
    pub(crate) fn plain_object_from_rows(
        &mut self,
        rows: &[(&str, OptionValue)],
    ) -> Result<Value, JsError> {
        let object = self.object();
        for (key, value) in rows {
            let value = match value {
                OptionValue::Str(text) => self.allocate_string(text.as_str().into()),
                OptionValue::Num(number) => Value::number(*number),
                OptionValue::Bool(flag) => Value::boolean(*flag),
                OptionValue::Val(value) => *value,
                OptionValue::Undef => Value::UNDEFINED,
                OptionValue::Absent => continue,
            };
            self.set_hidden_value(object, key, value)?;
        }
        Ok(object)
    }

    /// Runs `f` with the locale slot `kind.0` of `this`, or a TypeError saying `this` is not a
    /// `kind.1` object when the slot is missing.
    pub(crate) fn with_slots_checked<T>(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        kind: (&str, &str),
        f: impl FnOnce(&mut Self, String) -> Result<T, JsError>,
    ) -> Result<T, JsError> {
        let locale = intl_slot_string(self, p, this, kind.0, kind.1)?;
        f(self, locale)
    }

    /// A `formatToParts` array: one `{ type, value }` object per `(kind, value, extra)` part, plus
    /// the part's optional `(name, text)` property (`source` or `unit`).
    pub(crate) fn format_parts_array<K: Into<JsString>, V: Into<JsString>>(
        &mut self,
        parts: impl IntoIterator<Item = (K, V, Option<(&'static str, String)>)>,
    ) -> Result<Value, JsError> {
        let mut values = Vec::new();
        for (kind, value, extra) in parts {
            let kind = self.allocate_string(kind.into());
            let value = self.allocate_string(value.into());
            let mut rows = vec![
                ("type", OptionValue::Val(kind)),
                ("value", OptionValue::Val(value)),
            ];
            if let Some((name, text)) = extra {
                rows.push((name, OptionValue::Str(text)));
            }
            values.push(self.plain_object_from_rows(&rows)?);
        }
        let prototype = self.array_prototype_for_realm(self.realm.globals);
        Ok(self.allocate_array_of(prototype, &values))
    }

    pub(super) fn intl_supported_values_of(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let key = self.to_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        if key == "calendar" {
            let values = quench_intl::calendar_names()
                .into_iter()
                .map(String::from)
                .collect();
            return Ok(self.string_array(values));
        }
        let values: &[&str] = match key.as_str() {
            "collation" => quench_intl::COLLATIONS,
            "currency" => quench_intl::CURRENCIES,
            "numberingSystem" => quench_intl::NUMBERING_SYSTEMS,
            "unit" => quench_intl::UNITS,
            "timeZone" => {
                let values = quench_intl::supported_time_zones();
                return Ok(self.string_array(values));
            }
            _ => return Err(self.range_error(p, "invalid key".into())),
        };
        Ok(self.string_array(values.iter().map(|value| (*value).into()).collect()))
    }
}
