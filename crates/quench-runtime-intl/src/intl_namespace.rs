use crate::intl_number::intl_slot_string;
use crate::intl_prelude::*;
use crate::option_read::get_option;
use quench_intl::LocaleMatcher;

mod groups;
mod likely;
#[quench_macros::test_visible]
pub(crate) mod locale_object;
pub(crate) mod tags;

use groups::INTL_GROUPS;
pub(crate) use locale_object::IntlNamespaceLocaleVm;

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

const LOCALE_METHODS: &[(quench_runtime::bytecode::Atom, Native)] = &[
    (quench_runtime::static_atom!("toString"), Native::IntlLocaleToString),
    (quench_runtime::static_atom!("maximize"), Native::IntlLocaleMaximize),
    (quench_runtime::static_atom!("minimize"), Native::IntlLocaleMinimize),
    (quench_runtime::static_atom!("getCalendars"), Native::IntlLocaleGetCalendars),
    (quench_runtime::static_atom!("getCollations"), Native::IntlLocaleGetCollations),
    (quench_runtime::static_atom!("getHourCycles"), Native::IntlLocaleGetHourCycles),
    (quench_runtime::static_atom!("getNumberingSystems"), Native::IntlLocaleGetNumberingSystems),
    (quench_runtime::static_atom!("getTimeZones"), Native::IntlLocaleGetTimeZones),
    (quench_runtime::static_atom!("getTextInfo"), Native::IntlLocaleGetTextInfo),
    (quench_runtime::static_atom!("getWeekInfo"), Native::IntlLocaleGetWeekInfo),
];

const LOCALE_GETTERS: &[(quench_runtime::bytecode::Atom, Native)] = &[
    (quench_runtime::static_atom!("baseName"), Native::IntlLocaleBaseNameGetter),
    (quench_runtime::static_atom!("language"), Native::IntlLocaleLanguageGetter),
    (quench_runtime::static_atom!("script"), Native::IntlLocaleScriptGetter),
    (quench_runtime::static_atom!("region"), Native::IntlLocaleRegionGetter),
    (quench_runtime::static_atom!("variants"), Native::IntlLocaleVariantsGetter),
    (quench_runtime::static_atom!("calendar"), Native::IntlLocaleCalendarGetter),
    (quench_runtime::static_atom!("collation"), Native::IntlLocaleCollationGetter),
    (quench_runtime::static_atom!("hourCycle"), Native::IntlLocaleHourCycleGetter),
    (quench_runtime::static_atom!("caseFirst"), Native::IntlLocaleCaseFirstGetter),
    (quench_runtime::static_atom!("firstDayOfWeek"), Native::IntlLocaleFirstDayOfWeekGetter),
    (quench_runtime::static_atom!("numberingSystem"), Native::IntlLocaleNumberingSystemGetter),
    (quench_runtime::static_atom!("numeric"), Native::IntlLocaleNumericGetter),
];

/// `Intl.NumberFormat.prototype`'s members in key order.
const NUMBER_FORMAT_MEMBERS: [(quench_runtime::bytecode::Atom, Native); 5] = [
    (quench_runtime::static_atom!("resolvedOptions"), Native::IntlNumberFormatResolvedOptions),
    (quench_runtime::static_atom!("format"), Native::IntlNumberFormatFormatGetter),
    (quench_runtime::static_atom!("formatToParts"), Native::IntlNumberFormatFormatToParts),
    (quench_runtime::static_atom!("formatRange"), Native::IntlNumberFormatFormatRange),
    (quench_runtime::static_atom!("formatRangeToParts"), Native::IntlNumberFormatFormatRangeToParts),
];

#[quench_macros::ext(IntlNamespaceVm)]
impl Vm {
    /// The layer's `Intl` initializer. The namespace's own initializer (no environment) builds the
    /// namespace and binds it; a group's initializer installs that group alone.
    pub(super) fn install_intl_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let Some(env) = self.active_native_env() else {
            let intl = self.build_intl_namespace(program, object_prototype)?;
            return self.set_builtin_value_named(global, quench_runtime::static_atom!("Intl"), intl);
        };
        let (intl, index) = self.namespace_group_of_env(program, env)?;
        let (_, _, install) = INTL_GROUPS[index];
        install(self, program, intl, global, object_prototype)
    }

    /// The Intl namespace with its eager members and one lazy group per constructor, not bound to
    /// `Intl` on the global.
    fn build_intl_namespace(
        &mut self,
        program: &ResidualProgram,
        object_prototype: Value,
    ) -> Result<Value, JsError> {
        let global = self.realm.globals;
        let intl = self.allocate_object(Self::empty_object(object_prototype));
        let get_canonical_locales =
            self.native_in(Native::IntlGetCanonicalLocales, global, Some(global));
        self.install_builtin_static_function(intl, quench_runtime::static_atom!("getCanonicalLocales"), get_canonical_locales)?;
        let supported_values =
            self.native_in(Native::IntlSupportedValuesOf, global, Some(global));
        self.install_builtin_static_function(intl, quench_runtime::static_atom!("supportedValuesOf"), supported_values)?;
        self.install_builtin_to_string_tag(intl, "Intl")?;
        for (index, &(name, _, _)) in INTL_GROUPS.iter().enumerate() {
            self.define_namespace_group(program, intl, Native::IntlInitialize, index, &[name])?;
        }
        Ok(intl)
    }

    /// Defines `names` on `holder` as lazy group `index` of a namespace. The group's initializer is
    /// the namespace's `initialize` native, run with an environment that names the holder and the
    /// group, so it installs that group alone.
    pub(crate) fn define_namespace_group(
        &mut self,
        program: &ResidualProgram,
        holder: Value,
        initialize: Native,
        index: usize,
        names: &[quench_runtime::bytecode::Atom],
    ) -> Result<(), JsError> {
        let env = self.namespace_group_env(holder, index)?;
        let initializer = self.native_in(initialize, env, Some(self.realm.globals));
        let members = names.iter().map(|&name| (name, false)).collect::<Vec<_>>();
        self.define_lazy_members(program, holder, &members, initializer)
    }

    fn namespace_group_env(&mut self, holder: Value, index: usize) -> Result<Value, JsError> {
        let env = self.allocate_object(Self::empty_object(Value::NULL));
        self.set_hidden_value(env, HiddenSlot::NamespaceGroupHolder, holder)?;
        self.set_hidden_value(env, HiddenSlot::NamespaceGroupIndex, Value::number(index as f64))?;
        Ok(env)
    }

    /// The holder and group index a group initializer's environment names.
    pub(crate) fn namespace_group_of_env(
        &mut self,
        program: &ResidualProgram,
        env: Value,
    ) -> Result<(Value, usize), JsError> {
        let holder = self
            .hidden_value(env, HiddenSlot::NamespaceGroupHolder)
            .ok_or_else(|| JsError("namespace group without its holder".into()))?;
        let index = self
            .hidden_value(env, HiddenSlot::NamespaceGroupIndex)
            .ok_or_else(|| JsError("namespace group without its index".into()))?;
        let index = self.to_number(program, index)?;
        Ok((holder, index as usize))
    }

    /// Makes the member `member` of the realm's namespace `namespace` built, unless `built` holds.
    /// The namespace the realm's global binds builds it; once script no longer reaches one,
    /// `detached` builds a namespace that holds only the group.
    pub(crate) fn materialize_namespace_member(
        &mut self,
        program: &ResidualProgram,
        namespace: quench_runtime::bytecode::Atom,
        member: quench_runtime::bytecode::Atom,
        built: impl Fn(&Self) -> bool,
        detached: impl FnOnce(&mut Self) -> Result<Value, JsError>,
    ) -> Result<(), JsError> {
        if built(self) {
            return Ok(());
        }
        let global = self.realm.globals;
        let namespace_atom = namespace;
        let member_key = PropertyKey::string(member);
        self.materialize_lazy_data_property(program, global, PropertyKey::string(namespace_atom))?;
        if let Some(holder) = self
            .own_property(global, namespace_atom)
            .filter(|&value| self.is_object_like(value))
        {
            self.materialize_lazy_data_property(program, holder, member_key)?;
        }
        if !built(self) {
            let holder = detached(self)?;
            self.materialize_lazy_data_property(program, holder, member_key)?;
        }
        Ok(())
    }

    fn install_number_format_for_realm(
        &mut self,
        intl: Value,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let constructor = self.native_in(Native::IntlNumberFormat, global, Some(global));
        self.realm.intrinsics.set_intl(
            global,
            IntlIntrinsic::NumberFormatConstructor,
            constructor,
        );
        self.set_builtin_function_name(constructor, quench_runtime::static_atom!("NumberFormat"))?;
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
        self.set_builtin_value_named(intl, quench_runtime::static_atom!("NumberFormat"), constructor)?;
        let supported =
            self.native_in(Native::IntlNumberFormatSupportedLocalesOf, global, Some(global));
        self.set_builtin_function_name(supported, quench_runtime::static_atom!("supportedLocalesOf"))?;
        self.set_builtin_value_named(constructor, quench_runtime::static_atom!("supportedLocalesOf"), supported)
    }

    /// The prototype members in key order; `format` is a getter, the rest are methods.
    fn install_number_format_methods(
        &mut self,
        global: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        for (name, native) in NUMBER_FORMAT_MEMBERS {
            let function = self.native_in(native, global, Some(global));
            if native != Native::IntlNumberFormatFormatGetter {
                self.set_builtin_function_name(function, name)?;
                self.set_builtin_value_named(prototype, name, function)?;
                continue;
            }
            self.set_builtin_function_name(function, quench_runtime::static_atom!("get format"))?;
            self.set_builtin_value_named(prototype, name, function)?;
            let atom = name;
            self.set_property_attributes(
                prototype,
                PropertyKey::string(atom),
                PropertyAttributes::builtin_accessor(Some(function), None),
            );
        }
        Ok(())
    }

    /// Builds `constructor`'s lazy group of the current realm's Intl when it is not built yet, before
    /// a native that runs without observing the global `Intl` reads its intrinsics.
    pub(super) fn ensure_intl_constructor(
        &mut self,
        program: &ResidualProgram,
        constructor: Native,
    ) -> Result<(), JsError> {
        let Some(&(name, _, _)) = INTL_GROUPS.iter().find(|group| group.1 == constructor) else {
            return Err(JsError("invalid Intl constructor".into()));
        };
        self.materialize_namespace_member(
            program,
            quench_runtime::static_atom!("Intl"),
            name,
            |vm| vm.intl_constructor_built(constructor),
            |vm| {
                let object_prototype = vm.proto.object;
                vm.build_intl_namespace(program, object_prototype)
            },
        )
    }

    /// Whether `constructor`'s group has built its prototype in the current realm.
    fn intl_constructor_built(&self, constructor: Native) -> bool {
        Self::intl_constructor_prototype(constructor)
            .is_some_and(|slot| self.realm.intrinsics.intl(self.realm.globals, slot).is_some())
    }

    /// `ensure_intl_constructor` for `realm`'s group, run with `realm` as the active realm, so a
    /// lazy group materializes in the realm that owns it.
    pub(super) fn ensure_realm_intl_constructor(
        &mut self,
        program: &ResidualProgram,
        realm: Value,
        constructor: Native,
    ) -> Result<(), JsError> {
        let previous = self.switch_realm_global(realm);
        let result = self.ensure_intl_constructor(program, constructor);
        self.switch_realm_global(previous);
        result
    }

    fn install_intl_locale_for_realm(
        &mut self,
        intl: Value,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let locale = self.native_in(Native::IntlLocale, global, Some(global));
        let prototype = self.allocate_object(Self::empty_object(object_prototype));
        self.realm
            .intrinsics
            .set_intl(global, IntlIntrinsic::LocalePrototype, prototype);
        self.set_builtin_function_name(locale, quench_runtime::static_atom!("Locale"))?;
        self.link_frozen_constructor(locale, prototype)?;
        self.install_builtin_to_string_tag(prototype, "Intl.Locale")?;
        for &(name, native) in LOCALE_METHODS {
            let method = self.native_in(native, global, Some(global));
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        for &(name, native) in LOCALE_GETTERS {
            let getter = self.native_in(native, global, Some(global));
            let getter_name = format!("get {}", self.atom_name(name));
            self.set_builtin_function_name(getter, getter_name.as_str())?;
            self.set_builtin_value_named(prototype, name, getter)?;
            let atom = name;
            self.set_property_attributes(
                prototype,
                PropertyKey::string(atom),
                PropertyAttributes::builtin_accessor(Some(getter), None),
            );
        }
        self.set_builtin_value_named(intl, quench_runtime::static_atom!("Locale"), locale)
    }

    fn install_builtin_static_function(
        &mut self,
        object: Value,
        name: quench_runtime::bytecode::Atom,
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
        self.ensure_realm_intl_constructor(p, realm, constructor)?;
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
            self.set_hidden_value(object, *key, value)?;
        }
        Ok(object)
    }

    /// Runs `f` with the locale slot `kind.0` of `this`, or a TypeError saying `this` is not a
    /// `kind.1` object when the slot is missing.
    pub(crate) fn with_slots_checked<T>(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        kind: (HiddenSlot, &str),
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
