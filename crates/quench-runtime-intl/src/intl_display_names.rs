use crate::intl_prelude::*;
use std::ops::RangeInclusive;

pub(crate) const ALPHA2_LENGTH: usize = 2;
pub(crate) const SCRIPT_CODE_LENGTH: usize = 4;
const CURRENCY_CODE_LENGTH: usize = 3;
pub(crate) const REGION_DIGIT_LENGTH: usize = 3;
pub(crate) const VARIANT_DIGIT_LENGTH: usize = 4;
pub(crate) const SHORT_LANGUAGE_LENGTHS: RangeInclusive<usize> = 2..=3;
pub(crate) const LONG_SUBTAG_LENGTHS: RangeInclusive<usize> = 5..=8;
const SUBTAG_LENGTHS: RangeInclusive<usize> = 2..=8;
const CALENDAR_LENGTHS: RangeInclusive<usize> = 3..=8;
const ENGLISH_LANGUAGE_NAMES: &[(&str, &str)] = &[
    ("ar", "Arabic"),
    ("de", "German"),
    ("en", "English"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("ru", "Russian"),
    ("zh", "Chinese"),
];

const DISPLAY_NAMES_LOCALE_SLOT: &str = "\0quench:intl-display-names-locale";
const DISPLAY_NAMES_TYPE_SLOT: &str = "\0quench:intl-display-names-type";
const DISPLAY_NAMES_STYLE_SLOT: &str = "\0quench:intl-display-names-style";
const DISPLAY_NAMES_FALLBACK_SLOT: &str = "\0quench:intl-display-names-fallback";
const DISPLAY_NAMES_LANGUAGE_DISPLAY_SLOT: &str = "\0quench:intl-display-names-language-display";
const DISPLAY_NAMES_OPTIONS: &[(&str, &str, &str)] = &[
    ("localeMatcher", "best fit", "lookup|best fit"),
    ("style", "long", "long|short|narrow"),
    (
        "type",
        "",
        "language|region|script|currency|calendar|dateTimeField",
    ),
    ("fallback", "code", "code|none"),
    ("languageDisplay", "dialect", "dialect|standard"),
];
const DATE_TIME_FIELDS: &[&str] = &[
    "era",
    "year",
    "quarter",
    "month",
    "weekOfYear",
    "weekday",
    "day",
    "dayPeriod",
    "hour",
    "minute",
    "second",
    "timeZoneName",
];

#[quench_macros::ext(IntlDisplayNamesVm)]
impl Vm {
    pub(super) fn install_intl_display_names_for_realm(
        &mut self,
        program: &ResidualProgram,
        intl: Value,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let constructor = self.native_with_realm(Native::IntlDisplayNames, global, global);
        let prototype = self.allocate_object(Self::empty_object(object_prototype));
        self.core
            .realm
            .intrinsics
            .intl_display_names_constructors
            .insert(global, constructor);
        self.core
            .realm
            .intrinsics
            .intl_display_names_prototypes
            .insert(global, prototype);
        self.set_builtin_function_name(constructor, "DisplayNames")?;
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            immutable_data_attributes(),
        );
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.install_builtin_to_string_tag(prototype, "Intl.DisplayNames")?;
        self.install_display_names_methods(global, prototype, constructor)?;
        self.set_builtin_value_named(intl, "DisplayNames", constructor)?;
        let _ = program;
        Ok(())
    }

    fn install_display_names_methods(
        &mut self,
        global: Value,
        prototype: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        for (name, native, length) in [
            ("of", Native::IntlDisplayNamesOf, "of"),
            (
                "resolvedOptions",
                Native::IntlDisplayNamesResolvedOptions,
                "resolvedOptions",
            ),
        ] {
            let method = self.native_with_realm(native, global, global);
            self.set_builtin_function_name(method, length)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        let supported_locales =
            self.native_with_realm(Native::IntlDisplayNamesSupportedLocalesOf, global, global);
        self.set_builtin_function_name(supported_locales, "supportedLocalesOf")?;
        self.set_builtin_value_named(constructor, "supportedLocalesOf", supported_locales)
    }

    pub(super) fn intl_display_names_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied().chain([new_target]), |vm| {
            let prototype = vm.intl_instance_prototype(p, new_target, Native::IntlDisplayNames)?;
            vm.with_call_roots([prototype], |vm| {
                let locales = vm.canonical_locale_list(p, args.first().copied())?;
                let locale = locales.first().cloned().unwrap_or_else(|| "en-US".into());
                let options = vm.display_names_options(p, args.get(1).copied())?;
                let instance = vm.allocate_object(Self::empty_object(prototype));
                for (slot, value) in [
                    (DISPLAY_NAMES_LOCALE_SLOT, locale),
                    (DISPLAY_NAMES_TYPE_SLOT, options.display_type),
                    (DISPLAY_NAMES_STYLE_SLOT, options.style),
                    (DISPLAY_NAMES_FALLBACK_SLOT, options.fallback),
                    (
                        DISPLAY_NAMES_LANGUAGE_DISPLAY_SLOT,
                        options.language_display,
                    ),
                ] {
                    vm.set_hidden_string(instance, slot, &value)?;
                }
                Ok(instance)
            })
        })
    }

    fn display_names_options(
        &mut self,
        p: &ResidualProgram,
        value: Option<Value>,
    ) -> Result<DisplayNamesOptions, JsError> {
        let options = self.get_options_object(p, value)?;
        let mut parsed = DisplayNamesOptions::default();
        for (name, default, allowed) in DISPLAY_NAMES_OPTIONS {
            let atom = self.intern_atom(name);
            let value = self.get_property(p, options, atom)?;
            if value.is_undefined() {
                if default.is_empty() {
                    return Err(self.type_error(p, "options.type is required".into()));
                }
                parsed.set(name, (*default).into());
                continue;
            }
            let value = self.to_string(p, value)?;
            if !allowed.split('|').any(|candidate| candidate == value) {
                return Err(self.range_error(p, format!("invalid {name}")));
            }
            parsed.set(name, value);
        }
        Ok(parsed)
    }

    pub(super) fn intl_display_names_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let locale = self.display_names_slot(p, this, DISPLAY_NAMES_LOCALE_SLOT)?;
        match native {
            Native::IntlDisplayNamesOf => self.display_name_of(p, this, args, &locale),
            Native::IntlDisplayNamesResolvedOptions => self.display_names_resolved_options(p, this),
            _ => Err(JsError("invalid Intl.DisplayNames method".into())),
        }
    }

    fn display_name_of(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        locale: &str,
    ) -> Result<Value, JsError> {
        let code = self.to_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let kind = self.display_names_slot(p, this, DISPLAY_NAMES_TYPE_SLOT)?;
        if !valid_display_name_code(&code, &kind) {
            return Err(self.range_error(p, "invalid code".into()));
        }
        let fallback = self.display_names_slot(p, this, DISPLAY_NAMES_FALLBACK_SLOT)?;
        Ok(display_name_value(&code, &kind, locale, &fallback)
            .map_or(Value::UNDEFINED, |name| self.allocate_string(name.into())))
    }

    fn display_names_resolved_options(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let result = self.object();
        for (key, slot) in [
            ("locale", DISPLAY_NAMES_LOCALE_SLOT),
            ("style", DISPLAY_NAMES_STYLE_SLOT),
            ("type", DISPLAY_NAMES_TYPE_SLOT),
            ("fallback", DISPLAY_NAMES_FALLBACK_SLOT),
            ("languageDisplay", DISPLAY_NAMES_LANGUAGE_DISPLAY_SLOT),
        ] {
            let value = self.display_names_slot(p, this, slot)?;
            let atom = self.intern_atom(key);
            let value = self.allocate_string(value.into());
            self.set_property(result, atom, value)?;
        }
        let _ = p;
        Ok(result)
    }

    fn display_names_slot(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        slot: &str,
    ) -> Result<String, JsError> {
        self.hidden_string(object, slot)
            .ok_or_else(|| self.type_error(p, "not a DisplayNames object".into()))
    }
}

pub(crate) fn immutable_data_attributes() -> PropertyAttributes {
    PropertyAttributes {
        writable: false,
        enumerable: false,
        configurable: false,
        accessor: false,
        getter: None,
        setter: None,
    }
}

fn valid_display_name_code(code: &str, kind: &str) -> bool {
    match kind {
        "language" => valid_language_code(code),
        "region" => valid_region_code(code),
        "script" => valid_alpha_code(code, SCRIPT_CODE_LENGTH),
        "currency" => valid_alpha_code(code, CURRENCY_CODE_LENGTH),
        "calendar" => valid_calendar_code(code),
        "dateTimeField" => DATE_TIME_FIELDS.contains(&code),
        _ => false,
    }
}

fn valid_region_code(code: &str) -> bool {
    valid_alpha_code(code, ALPHA2_LENGTH)
        || (code.len() == REGION_DIGIT_LENGTH && code.bytes().all(|byte| byte.is_ascii_digit()))
}

fn valid_calendar_code(code: &str) -> bool {
    code.split('-').all(|part| {
        CALENDAR_LENGTHS.contains(&part.len())
            && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
    })
}

fn valid_alpha_code(code: &str, length: usize) -> bool {
    code.len() == length && code.bytes().all(|byte| byte.is_ascii_alphabetic())
}

fn valid_language_code(code: &str) -> bool {
    let mut parts = code.split('-');
    let language = parts.next().unwrap_or_default();
    if !valid_language_subtag(language) {
        return false;
    }
    let mut script_seen = false;
    let mut region_seen = false;
    let mut variants = FxHashSet::default();
    for part in parts {
        if !SUBTAG_LENGTHS.contains(&part.len()) {
            return false;
        }
        match language_subtag_kind(part) {
            LanguageSubtag::Script => {
                if script_seen {
                    return false;
                }
                script_seen = true;
            }
            LanguageSubtag::Region => {
                if region_seen {
                    return false;
                }
                region_seen = true;
            }
            LanguageSubtag::Variant => {
                if !variants.insert(part.to_ascii_lowercase()) {
                    return false;
                }
            }
            LanguageSubtag::Invalid => return false,
        }
    }
    true
}

fn valid_language_subtag(language: &str) -> bool {
    (SHORT_LANGUAGE_LENGTHS.contains(&language.len())
        || LONG_SUBTAG_LENGTHS.contains(&language.len()))
        && language.bytes().all(|byte| byte.is_ascii_alphabetic())
}

#[derive(PartialEq)]
enum LanguageSubtag {
    Script,
    Region,
    Variant,
    Invalid,
}

fn language_subtag_kind(part: &str) -> LanguageSubtag {
    if valid_alpha_code(part, SCRIPT_CODE_LENGTH) {
        LanguageSubtag::Script
    } else if valid_region_code(part) {
        LanguageSubtag::Region
    } else if is_variant_subtag(part) {
        LanguageSubtag::Variant
    } else {
        LanguageSubtag::Invalid
    }
}

fn is_variant_subtag(part: &str) -> bool {
    let digit_led = part.len() == VARIANT_DIGIT_LENGTH
        && part.as_bytes().first().is_some_and(u8::is_ascii_digit)
        && part[1..].bytes().all(|byte| byte.is_ascii_alphanumeric());
    (LONG_SUBTAG_LENGTHS.contains(&part.len())
        && part.bytes().all(|byte| byte.is_ascii_alphanumeric()))
        || digit_led
}

#[derive(Default)]
struct DisplayNamesOptions {
    display_type: String,
    style: String,
    fallback: String,
    language_display: String,
}

impl DisplayNamesOptions {
    fn set(&mut self, key: &str, value: String) {
        match key {
            "type" => self.display_type = value,
            "style" => self.style = value,
            "fallback" => self.fallback = value,
            "languageDisplay" => self.language_display = value,
            _ => {}
        }
    }
}

fn display_name_value(code: &str, kind: &str, locale: &str, fallback: &str) -> Option<String> {
    let language = code.split('-').next().unwrap_or(code);
    let name = if kind == "language" && locale.starts_with("en") {
        english_language_name(language)
    } else {
        None
    };
    name.map(str::to_owned)
        .or_else(|| known_code_name(kind, code))
        .or_else(|| (fallback == "code").then(|| code.to_owned()))
}

fn english_language_name(language: &str) -> Option<&'static str> {
    ENGLISH_LANGUAGE_NAMES
        .iter()
        .find(|entry| entry.0 == language)
        .map(|entry| entry.1)
}

fn known_code_name(kind: &str, code: &str) -> Option<String> {
    match kind {
        "currency" if quench_intl::CURRENCIES.contains(&code) => Some(code.to_owned()),
        "calendar" if quench_intl::CALENDARS.contains(&code) => Some(code.to_owned()),
        _ => None,
    }
}
