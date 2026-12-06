use crate::intl_display_names::immutable_data_attributes;
use crate::intl_prelude::*;

mod number;
mod polish;
mod unit;

use number::{relative_number, relative_number_parts};
use polish::{polish_relative_fractional_word, polish_relative_plural, polish_relative_word};
use unit::{normalize_relative_unit, relative_time_auto_phrase, relative_unit_word};

const RELATIVE_LOCALE_SLOT: &str = "\0quench:intl-relative-locale";
const RELATIVE_STYLE_SLOT: &str = "\0quench:intl-relative-style";
const RELATIVE_NUMERIC_SLOT: &str = "\0quench:intl-relative-numeric";
const RELATIVE_NUMBERING_SYSTEM_SLOT: &str = "\0quench:intl-relative-numbering-system";
const THOUSANDS_GROUP_LENGTH: usize = 3;
const POLISH_UNGROUPED_LIMIT: f64 = 10_000.0;
const KEYWORD_VALUE_PAIR_LENGTH: usize = 2;
const UNICODE_SHORT_TYPE_LENGTH: usize = 2;
#[quench_macros::ext(IntlRelativeVm)]
impl Vm {
    pub(super) fn install_intl_relative_time_format_for_realm(
        &mut self,
        intl: Value,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let constructor = self.native_with_realm(Native::IntlRelativeTimeFormat, global, global);
        self.set_builtin_function_name(constructor, "RelativeTimeFormat")?;
        let prototype = self.allocate_object(Self::empty_object(object_prototype));
        self.core
            .realm
            .intrinsics
            .intl_relative_time_format_prototypes
            .insert(global, prototype);
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            immutable_data_attributes(),
        );
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.install_builtin_to_string_tag(prototype, "Intl.RelativeTimeFormat")?;
        self.install_relative_methods(global, prototype, constructor)?;
        self.set_builtin_value_named(intl, "RelativeTimeFormat", constructor)
    }

    fn install_relative_methods(
        &mut self,
        global: Value,
        prototype: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        let resolved = self.native_with_realm(
            Native::IntlRelativeTimeFormatResolvedOptions,
            global,
            global,
        );
        self.set_builtin_function_name(resolved, "resolvedOptions")?;
        self.set_builtin_value_named(prototype, "resolvedOptions", resolved)?;
        for (name, native) in [
            ("format", Native::IntlRelativeTimeFormatFormat),
            ("formatToParts", Native::IntlRelativeTimeFormatFormatToParts),
        ] {
            let method = self.native_with_realm(native, global, global);
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        let supported = self.native_with_realm(
            Native::IntlRelativeTimeFormatSupportedLocalesOf,
            global,
            global,
        );
        self.set_builtin_function_name(supported, "supportedLocalesOf")?;
        self.set_builtin_value_named(constructor, "supportedLocalesOf", supported)
    }

    pub(super) fn intl_relative_time_format_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::IntlRelativeTimeFormat => {
                Err(self.type_error(p, "RelativeTimeFormat requires 'new'".into()))
            }
            Native::IntlRelativeTimeFormatFormat | Native::IntlRelativeTimeFormatFormatToParts => {
                self.intl_relative_time_format_value(p, native, this, args)
            }
            _ => Err(JsError("invalid RelativeTimeFormat operation".into())),
        }
    }

    fn intl_relative_time_format_value(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let slots = self.relative_format_slots(p, this)?;
        let value = self.to_number(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        if !value.is_finite() {
            return Err(self.range_error(p, "value must be finite".into()));
        }
        let unit_value = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let unit = self.to_string(p, unit_value)?;
        let unit = normalize_relative_unit(&unit)
            .ok_or_else(|| self.range_error(p, "invalid unit".into()))?;
        let parts = relative_time_parts(
            value,
            unit,
            &slots.style,
            &slots.numeric,
            &slots.locale,
            &slots.numbering_system,
        );
        match native {
            Native::IntlRelativeTimeFormatFormat => Ok(self.allocate_string(
                parts
                    .into_iter()
                    .map(|part| part.value)
                    .collect::<String>()
                    .into(),
            )),
            Native::IntlRelativeTimeFormatFormatToParts => {
                self.relative_parts_array(p, parts, unit)
            }
            _ => Err(JsError("invalid RelativeTimeFormat operation".into())),
        }
    }

    fn relative_format_slots(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<RelativeFormatSlots, JsError> {
        let locale = self
            .hidden_string(this, RELATIVE_LOCALE_SLOT)
            .ok_or_else(|| self.type_error(p, "incompatible RelativeTimeFormat receiver".into()))?;
        let style = self
            .hidden_string(this, RELATIVE_STYLE_SLOT)
            .unwrap_or_else(|| "long".into());
        let numeric = self
            .hidden_string(this, RELATIVE_NUMERIC_SLOT)
            .unwrap_or_else(|| "always".into());
        let numbering_system = self
            .hidden_string(this, RELATIVE_NUMBERING_SYSTEM_SLOT)
            .unwrap_or_else(|| "latn".into());
        Ok(RelativeFormatSlots {
            locale,
            style,
            numeric,
            numbering_system,
        })
    }

    fn relative_parts_array(
        &mut self,
        p: &ResidualProgram,
        parts: Vec<RelativeTimePart>,
        unit: &str,
    ) -> Result<Value, JsError> {
        let values = parts
            .into_iter()
            .map(|part| {
                let object = self.object();
                let part_type = self.allocate_string(part.kind.into());
                self.set_named(p, object, "type", part_type)?;
                let part_value = self.allocate_string(part.value.into());
                self.set_named(p, object, "value", part_value)?;
                if part.unit {
                    let part_unit = self.allocate_string(unit.into());
                    self.set_named(p, object, "unit", part_unit)?;
                }
                Ok(object)
            })
            .collect::<Result<Vec<_>, JsError>>()?;
        Ok(
            self.allocate_array(quench_runtime::library_surface::ArrayObject::new(
                Self::empty_object(self.prototypes.array_proto),
                values,
            )),
        )
    }

    pub(super) fn intl_relative_time_format_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied().chain([new_target]), |vm| {
            let prototype =
                vm.intl_instance_prototype(p, new_target, Native::IntlRelativeTimeFormat)?;
            vm.with_call_roots([prototype], |vm| {
                let locales = vm.canonical_locale_list(p, args.first().copied())?;
                let locale = locales.first().cloned().unwrap_or_else(|| "en-US".into());
                let options = vm.relative_options_object(p, args.get(1).copied())?;
                vm.create_relative_instance(p, prototype, options, locale)
            })
        })
    }

    fn relative_options_object(
        &mut self,
        p: &ResidualProgram,
        value: Option<Value>,
    ) -> Result<Value, JsError> {
        match value.filter(|value| !value.is_undefined()) {
            Some(value) if value.is_null() => {
                Err(self.type_error(p, "options must not be null".into()))
            }
            Some(value) => self.box_object(value),
            None => Ok(self.allocate_object(Self::empty_object(Value::NULL))),
        }
    }

    fn create_relative_instance(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
        options: Value,
        mut locale: String,
    ) -> Result<Value, JsError> {
        self.with_call_roots([options], |vm| {
            vm.string_option(
                p,
                options,
                "localeMatcher",
                "best fit",
                &["lookup", "best fit"],
            )?;
            let numbering_system = vm.relative_numbering_system(p, options, &mut locale)?;
            let style =
                vm.string_option(p, options, "style", "long", &["long", "short", "narrow"])?;
            let numeric = vm.string_option(p, options, "numeric", "always", &["always", "auto"])?;

            let instance = vm.allocate_object(Self::empty_object(prototype));
            let slots = RelativeFormatSlots {
                locale,
                style,
                numeric,
                numbering_system,
            };
            vm.store_relative_slots(instance, &slots)?;
            Ok(instance)
        })
    }

    fn store_relative_slots(
        &mut self,
        instance: Value,
        slots: &RelativeFormatSlots,
    ) -> Result<(), JsError> {
        self.set_hidden_string(instance, RELATIVE_LOCALE_SLOT, &slots.locale)?;
        self.set_hidden_string(instance, RELATIVE_STYLE_SLOT, &slots.style)?;
        self.set_hidden_string(instance, RELATIVE_NUMERIC_SLOT, &slots.numeric)?;
        self.set_hidden_string(
            instance,
            RELATIVE_NUMBERING_SYSTEM_SLOT,
            &slots.numbering_system,
        )
    }

    fn relative_numbering_system(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        locale: &mut String,
    ) -> Result<String, JsError> {
        let numbering_system_atom = self.intern_atom("numberingSystem");
        let numbering_system = self.get_property(p, options, numbering_system_atom)?;
        let locale_numbering_system = locale_unicode_numbering_system(locale);
        let option_numbering_system = if numbering_system.is_undefined() {
            None
        } else {
            let requested = self.to_string(p, numbering_system)?.to_ascii_lowercase();
            if !quench_intl::valid_unicode_type(&requested) {
                return Err(self.range_error(p, "invalid numberingSystem".into()));
            }
            Some(requested)
        };
        let numbering_system = option_numbering_system
            .as_ref()
            .filter(|value| quench_intl::NUMBERING_SYSTEMS.contains(&value.as_str()))
            .or_else(|| {
                locale_numbering_system
                    .as_ref()
                    .filter(|value| quench_intl::NUMBERING_SYSTEMS.contains(&value.as_str()))
            })
            .cloned()
            .unwrap_or_else(|| quench_intl::default_numbering_system(locale).into());
        if locale_numbering_system.as_ref() != Some(&numbering_system)
            && option_numbering_system.is_some()
        {
            *locale = locale
                .split_once("-u-")
                .map_or_else(|| locale.clone(), |(base, _)| base.into());
        }
        Ok(numbering_system)
    }

    pub(super) fn intl_relative_time_format_resolved_options(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let locale = self
            .hidden_string(this, RELATIVE_LOCALE_SLOT)
            .ok_or_else(|| self.type_error(p, "incompatible RelativeTimeFormat receiver".into()))?;
        let result = self.object();
        for (property, slot) in [
            ("locale", RELATIVE_LOCALE_SLOT),
            ("style", RELATIVE_STYLE_SLOT),
            ("numeric", RELATIVE_NUMERIC_SLOT),
            ("numberingSystem", RELATIVE_NUMBERING_SYSTEM_SLOT),
        ] {
            let value = self
                .hidden_string(this, slot)
                .unwrap_or_else(|| locale.clone());
            let value = self.allocate_string(value.into());
            self.set_named(p, result, property, value)?;
        }
        Ok(result)
    }

    pub(super) fn string_option(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        name: &str,
        default: &str,
        allowed: &[&str],
    ) -> Result<String, JsError> {
        let atom = self.intern_atom(name);
        let value = self.get_property(p, options, atom)?;
        if value.is_undefined() {
            return Ok(default.into());
        }
        let value = self.to_string(p, value)?;
        if allowed.contains(&value.as_str()) {
            Ok(value)
        } else {
            Err(self.range_error(p, format!("invalid {name}")))
        }
    }
}

struct RelativeFormatSlots {
    locale: String,
    style: String,
    numeric: String,
    numbering_system: String,
}

struct RelativeTimePart {
    kind: &'static str,
    value: String,
    unit: bool,
}

fn literal_part(value: String) -> RelativeTimePart {
    RelativeTimePart {
        kind: "literal",
        value,
        unit: false,
    }
}

fn locale_unicode_numbering_system(locale: &str) -> Option<String> {
    let (_, extension) = locale.split_once("-u-")?;
    let parts = extension.split('-').collect::<Vec<_>>();
    parts.windows(KEYWORD_VALUE_PAIR_LENGTH).find_map(|pair| {
        (pair[0] == "nu" && pair[1].len() > UNICODE_SHORT_TYPE_LENGTH).then(|| pair[1].to_owned())
    })
}

fn relative_time_parts(
    value: f64,
    unit: &str,
    style: &str,
    numeric: &str,
    locale: &str,
    numbering_system: &str,
) -> Vec<RelativeTimePart> {
    if numeric == "auto"
        && let Some(text) = relative_time_auto_phrase(value, unit)
    {
        return vec![literal_part(text.into())];
    }
    let magnitude = value.abs();
    let (prefix, suffix, word) = relative_affixes(value, unit, style, locale);
    let mut parts = Vec::new();
    if !prefix.is_empty() {
        parts.push(literal_part(prefix.into()));
    }
    let text = relative_number(magnitude, locale);
    parts.extend(relative_number_parts(&text, locale, numbering_system));
    parts.push(literal_part(format!(" {word}{suffix}")));
    parts
}

fn relative_affixes(
    value: f64,
    unit: &str,
    style: &str,
    locale: &str,
) -> (&'static str, &'static str, &'static str) {
    let negative = value.is_sign_negative();
    let magnitude = value.abs();
    if locale.starts_with("pl") {
        let word = if magnitude.fract() != 0.0 {
            polish_relative_fractional_word(unit, style)
        } else {
            polish_relative_word(unit, style, polish_relative_plural(magnitude))
        };
        (
            if negative { "" } else { "za " },
            if negative { " temu" } else { "" },
            word,
        )
    } else {
        let word = relative_unit_word(unit, style, magnitude != 1.0);
        (
            if negative { "" } else { "in " },
            if negative { " ago" } else { "" },
            word,
        )
    }
}
