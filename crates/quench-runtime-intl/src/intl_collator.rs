use crate::intl_display_names::immutable_data_attributes;
use crate::intl_prelude::*;

mod locale;
mod request;

use locale::normalize_collator_locale;
use request::{CollatorOverrides, CollatorRequest, ResolvedCollator, boolean_value};

const DEFAULT_COLLATOR_LOCALE: &str = "en";
const COLLATOR_LOCALE_SLOT: &str = "\0quench:intl-collator-locale";
const COLLATOR_USAGE_SLOT: &str = "\0quench:intl-collator-usage";
const COLLATOR_SENSITIVITY_SLOT: &str = "\0quench:intl-collator-sensitivity";
const COLLATOR_IGNORE_PUNCTUATION_SLOT: &str = "\0quench:intl-collator-ignore-punctuation";
const COLLATOR_NUMERIC_SLOT: &str = "\0quench:intl-collator-numeric";
const COLLATOR_CASE_FIRST_SLOT: &str = "\0quench:intl-collator-case-first";
const COLLATOR_COLLATION_SLOT: &str = "\0quench:intl-collator-collation";
const COLLATOR_BOUND_COMPARE_SLOT: &str = "\0quench:intl-collator-bound-compare";

#[quench_macros::ext(IntlCollatorVm)]
impl Vm {
    pub(super) fn install_intl_collator_for_realm(
        &mut self,
        program: &ResidualProgram,
        intl: Value,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let constructor = self.native_with_realm(Native::IntlCollator, global, global);
        self.core
            .realm
            .intrinsics
            .intl_collator_constructors
            .insert(global, constructor);
        self.set_builtin_function_name(constructor, "Collator")?;
        let prototype = self.allocate_object(Self::empty_object(object_prototype));
        self.core
            .realm
            .intrinsics
            .intl_collator_prototypes
            .insert(global, prototype);
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        self.set_non_writable_property(constructor, "prototype");
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.install_builtin_to_string_tag(prototype, "Intl.Collator")?;
        self.install_collator_accessors(global, prototype)?;
        self.set_builtin_value_named(intl, "Collator", constructor)?;
        let supported =
            self.native_with_realm(Native::IntlCollatorSupportedLocalesOf, global, global);
        self.set_builtin_function_name(supported, "supportedLocalesOf")?;
        self.set_builtin_value_named(constructor, "supportedLocalesOf", supported)?;
        let _ = program;
        Ok(())
    }

    fn install_collator_accessors(
        &mut self,
        global: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        let resolved = self.native_with_realm(Native::IntlCollatorResolvedOptions, global, global);
        self.set_builtin_function_name(resolved, "resolvedOptions")?;
        self.set_builtin_value_named(prototype, "resolvedOptions", resolved)?;
        let compare_getter =
            self.native_with_realm(Native::IntlCollatorCompareGetter, global, global);
        self.set_builtin_function_name(compare_getter, "get compare")?;
        let compare_atom = self.intern_atom("compare");
        self.set_builtin_value_named(prototype, "compare", compare_getter)?;
        self.set_property_attributes(
            prototype,
            PropertyKey::string(compare_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: true,
                getter: Some(compare_getter),
                setter: None,
            },
        );
        Ok(())
    }

    pub(super) fn set_non_writable_property(&mut self, object: Value, name: &str) {
        let atom = self.intern_atom(name);
        self.set_property_attributes(
            object,
            PropertyKey::string(atom),
            immutable_data_attributes(),
        );
    }

    pub(super) fn intl_collator_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied().chain([new_target]), |self_| {
            let prototype = self_.intl_instance_prototype(p, new_target, Native::IntlCollator)?;
            self_.with_call_roots([prototype], |vm| {
                let requested_locale = vm.collator_locale(p, args.first().copied())?;
                let request = vm.collator_options(p, args.get(1).copied())?;
                let resolved = normalize_collator_locale(&requested_locale, request);

                let collator = vm.allocate_object(Self::empty_object(prototype));
                vm.store_collator_slots(collator, &resolved)?;
                Ok(collator)
            })
        })
    }

    fn store_collator_slots(
        &mut self,
        collator: Value,
        resolved: &ResolvedCollator,
    ) -> Result<(), JsError> {
        self.set_collator_string(collator, COLLATOR_LOCALE_SLOT, &resolved.locale)?;
        self.set_collator_string(collator, COLLATOR_USAGE_SLOT, &resolved.usage)?;
        self.set_collator_string(collator, COLLATOR_SENSITIVITY_SLOT, &resolved.sensitivity)?;
        self.set_collator_string(collator, COLLATOR_CASE_FIRST_SLOT, &resolved.case_first)?;
        self.set_collator_string(collator, COLLATOR_COLLATION_SLOT, &resolved.collation)?;
        self.set_collator_value(
            collator,
            COLLATOR_IGNORE_PUNCTUATION_SLOT,
            boolean_value(resolved.ignore_punctuation),
        )?;
        self.set_collator_value(
            collator,
            COLLATOR_NUMERIC_SLOT,
            boolean_value(resolved.numeric),
        )
    }

    pub(super) fn collator_locale(
        &mut self,
        p: &ResidualProgram,
        locales: Option<Value>,
    ) -> Result<String, JsError> {
        Ok(self
            .canonical_locale_list(p, locales)?
            .into_iter()
            .next()
            .unwrap_or_else(|| DEFAULT_COLLATOR_LOCALE.into()))
    }

    fn collator_options(
        &mut self,
        p: &ResidualProgram,
        options: Option<Value>,
    ) -> Result<CollatorRequest, JsError> {
        let mut request = CollatorRequest::with_defaults();
        let Some(options) = options.filter(|value| !value.is_undefined()) else {
            return Ok(request);
        };
        if options.is_null() {
            return Err(self.type_error(p, "options must not be null".into()));
        }
        let options = self.box_object(options)?;
        self.with_call_roots([options], |self_| {
            for key in [
                "usage",
                "localeMatcher",
                "collation",
                "numeric",
                "caseFirst",
                "sensitivity",
                "ignorePunctuation",
            ] {
                let atom = self_.intern_atom(key);
                let value = self_.get_property(p, options, atom)?;
                if value.is_undefined() {
                    continue;
                }
                self_.apply_collator_option(p, &mut request, key, value)?;
            }
            Ok(request)
        })
    }

    fn apply_collator_option(
        &mut self,
        p: &ResidualProgram,
        request: &mut CollatorRequest,
        key: &str,
        value: Value,
    ) -> Result<(), JsError> {
        match key {
            "usage" => {
                request.usage = self.validated_option_string(p, value, &["sort", "search"], key)?;
            }
            "localeMatcher" => {
                self.validated_option_string(p, value, &["lookup", "best fit"], key)?;
            }
            "collation" => request.collation = Some(self.to_string(p, value)?),
            "numeric" => {
                request.numeric = self.truthy(value);
                request.overrides.numeric = true;
            }
            "caseFirst" => {
                request.case_first =
                    self.validated_option_string(p, value, &["upper", "lower", "false"], key)?;
                request.overrides.case_first = true;
            }
            "sensitivity" => {
                request.sensitivity = self.validated_option_string(
                    p,
                    value,
                    &["base", "accent", "case", "variant"],
                    key,
                )?;
            }
            "ignorePunctuation" => {
                request.ignore_punctuation = self.truthy(value);
                request.overrides.ignore_punctuation = true;
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    fn validated_option_string(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        allowed: &[&str],
        name: &str,
    ) -> Result<String, JsError> {
        let text = self.to_string(p, value)?;
        validate_collator_option(p, self, &text, allowed, name)?;
        Ok(text)
    }

    pub(super) fn intl_collator_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::IntlCollator => {
                let constructor = self
                    .realm
                    .intrinsics
                    .intl_collator_constructors
                    .get(&self.core.realm.globals)
                    .copied()
                    .ok_or_else(|| JsError("Intl.Collator intrinsic is not installed".into()))?;
                self.intl_collator_construct(p, args, constructor)
            }
            Native::IntlCollatorCompareGetter => self.collator_compare_getter(p, this),
            Native::IntlCollatorCompare => self.collator_compare(p, this, args),
            Native::IntlCollatorResolvedOptions => self.collator_resolved_options(p, this),
            Native::IntlCollatorSupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale)
            }
            _ => Err(JsError("invalid Intl.Collator method".into())),
        }
    }

    fn collator_compare_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots([this], |self_| {
            if self_.collator_locale_slot(this).is_none() {
                return Err(self_.type_error(p, "not an Intl object".into()));
            }
            if let Some(bound) = self_.collator_value_slot(this, COLLATOR_BOUND_COMPARE_SLOT) {
                return Ok(bound);
            }
            let bound = self_.bind_collator_compare(p, this)?;
            self_.set_collator_value(this, COLLATOR_BOUND_COMPARE_SLOT, bound)?;
            Ok(bound)
        })
    }

    fn bind_collator_compare(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let compare = self.native_with_realm(
            Native::IntlCollatorCompare,
            Value::NULL,
            self.core.realm.globals,
        );
        self.set_builtin_function_name(compare, "compare")?;
        let bound = self.bind_function(p, compare, &[this])?;
        let name = self.allocate_string("".into());
        let name_atom = self.intern_atom("name");
        self.set_property_attributes(
            bound,
            PropertyKey::string(name_atom),
            PropertyAttributes {
                writable: true,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.set_property_with_attributes(
            bound,
            name_atom,
            name,
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        )?;
        Ok(bound)
    }

    fn collator_compare(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied().chain([this]), |self_| {
            let collation = self_
                .collator_collation(this)
                .ok_or_else(|| self_.type_error(p, "not an Intl object".into()))?;
            let left =
                self_.coerce_js_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
            let right =
                self_.coerce_js_string(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
            Ok(Value::number(
                collation.compare(left.host_string(), right.host_string()),
            ))
        })
    }

    /// The collation an `Intl.Collator` resolved, `None` for anything else.
    fn collator_collation(&self, collator: Value) -> Option<Collation> {
        let locale = self.collator_locale_slot(collator)?;
        let string = |slot, default: &str| {
            self.collator_string_slot(collator, slot)
                .unwrap_or_else(|| default.into())
        };
        let sensitivity = string(COLLATOR_SENSITIVITY_SLOT, "variant");
        let (usage, case_first) = (
            string(COLLATOR_USAGE_SLOT, "sort"),
            string(COLLATOR_CASE_FIRST_SLOT, "false"),
        );
        let options = quench_intl::CollatorOptions {
            ignore_punctuation: self.collator_bool_slot(collator, COLLATOR_IGNORE_PUNCTUATION_SLOT),
            sensitivity: &sensitivity,
            usage: &usage,
            numeric: self.collator_bool_slot(collator, COLLATOR_NUMERIC_SLOT),
            case_first: &case_first,
        };
        Some(Collation(quench_intl::resolve_collator(&locale, &options)))
    }

    /// `String.prototype.localeCompare`'s collation for `locales` and `options`: a collator
    /// constructed from them, except that without either it is the collation the host's
    /// default locale resolves, built once.
    pub(super) fn locale_compare_collation(
        &mut self,
        p: &ResidualProgram,
        locales: Value,
        options: Value,
    ) -> Result<std::rc::Rc<Collation>, JsError> {
        let default = locales.is_undefined() && options.is_undefined();
        if default && let Some(collation) = &self.object_tables.default_collation {
            return Ok(collation.clone());
        }
        // `localeCompare` runs without observing the global `Intl`: its group may still be lazy.
        self.ensure_intl_intrinsics(p)?;
        let constructor = self
            .realm
            .intrinsics
            .intl_collator_constructors
            .get(&self.core.realm.globals)
            .copied()
            .ok_or_else(|| JsError("Intl.Collator intrinsic is not installed".into()))?;
        let collator = self.intl_collator_construct(p, &[locales, options], constructor)?;
        let collation = std::rc::Rc::new(
            self.collator_collation(collator)
                .ok_or_else(|| JsError("Intl.Collator construction lost its collation".into()))?,
        );
        if default {
            self.object_tables.default_collation = Some(collation.clone());
        }
        Ok(collation)
    }

    fn collator_resolved_options(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let locale = self
            .collator_locale_slot(this)
            .ok_or_else(|| self.type_error(p, "not an Intl object".into()))?;
        let result = self.allocate_object(Self::empty_object(self.prototypes.object_proto));
        for (key, value) in [
            ("locale", self.allocate_string(locale.into())),
            (
                "usage",
                self.optional_collator_string_value(this, COLLATOR_USAGE_SLOT),
            ),
            (
                "sensitivity",
                self.optional_collator_string_value(this, COLLATOR_SENSITIVITY_SLOT),
            ),
            (
                "ignorePunctuation",
                boolean_value(self.collator_bool_slot(this, COLLATOR_IGNORE_PUNCTUATION_SLOT)),
            ),
            ("collation", self.collator_collation_value(this)),
            (
                "numeric",
                boolean_value(self.collator_bool_slot(this, COLLATOR_NUMERIC_SLOT)),
            ),
            (
                "caseFirst",
                self.optional_collator_string_value(this, COLLATOR_CASE_FIRST_SLOT),
            ),
        ] {
            let atom = self.intern_atom(key);
            self.set_property(result, atom, value)?;
        }
        Ok(result)
    }

    fn optional_collator_string_value(&mut self, collator: Value, slot: &str) -> Value {
        match self.collator_string_slot(collator, slot) {
            Some(text) => self.allocate_string(text.into()),
            None => Value::UNDEFINED,
        }
    }

    fn collator_collation_value(&mut self, collator: Value) -> Value {
        let collation = self
            .collator_string_slot(collator, COLLATOR_COLLATION_SLOT)
            .unwrap_or_else(|| "default".into());
        self.allocate_string(collation.into())
    }

    fn set_collator_string(
        &mut self,
        object: Value,
        key: &str,
        value: &str,
    ) -> Result<(), JsError> {
        let value = self.allocate_string(value.into());
        self.set_collator_value(object, key, value)
    }

    fn set_collator_value(
        &mut self,
        object: Value,
        key: &str,
        value: Value,
    ) -> Result<(), JsError> {
        let atom = self.intern_atom(key);
        self.set_property(object, atom, value)
    }

    fn collator_value_slot(&self, object: Value, key: &str) -> Option<Value> {
        self.lookup_atom(key)
            .and_then(|atom| self.own_property(object, atom))
    }

    fn collator_string_slot(&self, object: Value, key: &str) -> Option<String> {
        self.collator_value_slot(object, key)
            .and_then(|value| self.heap_reads().string(value).map(ToString::to_string))
    }

    fn collator_bool_slot(&self, object: Value, key: &str) -> bool {
        self.collator_value_slot(object, key)
            .is_some_and(|value| self.truthy(value))
    }

    fn collator_locale_slot(&self, object: Value) -> Option<String> {
        self.collator_string_slot(object, COLLATOR_LOCALE_SLOT)
    }
}

fn validate_collator_option(
    p: &ResidualProgram,
    vm: &mut Vm,
    value: &str,
    allowed: &[&str],
    name: &str,
) -> Result<(), JsError> {
    if allowed.contains(&value) {
        Ok(())
    } else {
        Err(vm.range_error(p, format!("invalid {name}")))
    }
}
