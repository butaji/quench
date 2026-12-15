use crate::intl_prelude::*;
use crate::option_read::get_option;
use quench_intl::LocaleMatcher;
use quench_temporal::{OptionEnum, option_enum};
use std::ops::RangeInclusive;

option_enum! {
    /// The `type` option: the kind of code `of` names.
    pub(crate) enum DisplayNamesType {
        Language = ["language"],
        Region = ["region"],
        Script = ["script"],
        Currency = ["currency"],
        Calendar = ["calendar"],
        DateTimeField = ["dateTimeField"],
    }
}

option_enum! {
    /// The `style` option: the full, short or narrow display names.
    pub(crate) enum DisplayNamesStyle {
        Long = ["long"],
        Short = ["short"],
        Narrow = ["narrow"],
    }
}

option_enum! {
    /// The `fallback` option: what `of` returns for a code without a name.
    pub(crate) enum DisplayNamesFallback {
        Code = ["code"],
        NoFallback = ["none"],
    }
}

option_enum! {
    /// The `languageDisplay` option: dialect names or standard names.
    pub(crate) enum LanguageDisplay {
        Dialect = ["dialect"],
        Standard = ["standard"],
    }
}

pub(crate) use quench_intl::{REGION_DIGIT_LENGTH, SHORT_LANGUAGE_LENGTHS};

pub(crate) const ALPHA2_LENGTH: usize = 2;
pub(crate) const SCRIPT_CODE_LENGTH: usize = 4;
const CURRENCY_CODE_LENGTH: usize = 3;
pub(crate) const VARIANT_DIGIT_LENGTH: usize = 4;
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
        self.realm.intrinsics.set_intl(
            global,
            IntlIntrinsic::DisplayNamesConstructor,
            constructor,
        );
        self.realm.intrinsics.set_intl(
            global,
            IntlIntrinsic::DisplayNamesPrototype,
            prototype,
        );
        self.set_builtin_function_name(constructor, "DisplayNames")?;
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            PropertyAttributes::FROZEN,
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
                    (DISPLAY_NAMES_LOCALE_SLOT, locale.as_str()),
                    (DISPLAY_NAMES_TYPE_SLOT, options.display_type.name()),
                    (DISPLAY_NAMES_STYLE_SLOT, options.style.name()),
                    (DISPLAY_NAMES_FALLBACK_SLOT, options.fallback.name()),
                    (
                        DISPLAY_NAMES_LANGUAGE_DISPLAY_SLOT,
                        options.language_display.name(),
                    ),
                ] {
                    vm.set_hidden_string(instance, slot, value)?;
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
        get_option::<LocaleMatcher>(self, p, options, "localeMatcher")?;
        let style = get_option(self, p, options, "style")?.unwrap_or(DisplayNamesStyle::Long);
        let display_type = get_option::<DisplayNamesType>(self, p, options, "type")?
            .ok_or_else(|| self.type_error(p, "options.type is required".into()))?;
        let fallback =
            get_option(self, p, options, "fallback")?.unwrap_or(DisplayNamesFallback::Code);
        let language_display =
            get_option(self, p, options, "languageDisplay")?.unwrap_or(LanguageDisplay::Dialect);
        Ok(DisplayNamesOptions {
            display_type,
            style,
            fallback,
            language_display,
        })
    }

    pub(super) fn intl_display_names_of(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let locale = self.display_names_slot(p, this, DISPLAY_NAMES_LOCALE_SLOT)?;
        self.display_name_of(p, this, args, &locale)
    }

    pub(super) fn intl_display_names_resolved_options(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.display_names_slot(p, this, DISPLAY_NAMES_LOCALE_SLOT)?;
        self.display_names_resolved_options(p, this)
    }

    fn display_name_of(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        locale: &str,
    ) -> Result<Value, JsError> {
        let code = self.to_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let kind =
            display_names_option::<DisplayNamesType>(self, p, this, DISPLAY_NAMES_TYPE_SLOT)?;
        if !valid_display_name_code(&code, kind) {
            return Err(self.range_error(p, "invalid code".into()));
        }
        let fallback = display_names_option::<DisplayNamesFallback>(
            self,
            p,
            this,
            DISPLAY_NAMES_FALLBACK_SLOT,
        )?;
        Ok(display_name_value(&code, kind, locale, fallback)
            .map_or(Value::UNDEFINED, |name| self.allocate_string(name.into())))
    }

    fn display_names_resolved_options(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let locale = self.display_names_slot(p, this, DISPLAY_NAMES_LOCALE_SLOT)?;
        let style =
            display_names_option::<DisplayNamesStyle>(self, p, this, DISPLAY_NAMES_STYLE_SLOT)?;
        let display_type =
            display_names_option::<DisplayNamesType>(self, p, this, DISPLAY_NAMES_TYPE_SLOT)?;
        let fallback = display_names_option::<DisplayNamesFallback>(
            self,
            p,
            this,
            DISPLAY_NAMES_FALLBACK_SLOT,
        )?;
        let language_display = display_names_option::<LanguageDisplay>(
            self,
            p,
            this,
            DISPLAY_NAMES_LANGUAGE_DISPLAY_SLOT,
        )?;
        let result = self.object();
        for (key, value) in [
            ("locale", locale.as_str()),
            ("style", style.name()),
            ("type", display_type.name()),
            ("fallback", fallback.name()),
            ("languageDisplay", language_display.name()),
        ] {
            let atom = self.intern_atom(key);
            let value = self.allocate_string(value.into());
            self.set_property(result, atom, value)?;
        }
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

/// The option variant a DisplayNames slot stores, or a TypeError when the object has no such slot.
fn display_names_option<T: OptionEnum>(
    vm: &mut Vm,
    p: &ResidualProgram,
    object: Value,
    slot: &str,
) -> Result<T, JsError> {
    crate::intl_number::hidden_option(vm, object, slot)
        .ok_or_else(|| vm.type_error(p, "not a DisplayNames object".into()))
}

fn valid_display_name_code(code: &str, kind: DisplayNamesType) -> bool {
    match kind {
        DisplayNamesType::Language => valid_language_code(code),
        DisplayNamesType::Region => valid_region_code(code),
        DisplayNamesType::Script => valid_alpha_code(code, SCRIPT_CODE_LENGTH),
        DisplayNamesType::Currency => valid_alpha_code(code, CURRENCY_CODE_LENGTH),
        DisplayNamesType::Calendar => valid_calendar_code(code),
        DisplayNamesType::DateTimeField => DATE_TIME_FIELDS.contains(&code),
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

struct DisplayNamesOptions {
    display_type: DisplayNamesType,
    style: DisplayNamesStyle,
    fallback: DisplayNamesFallback,
    language_display: LanguageDisplay,
}

fn display_name_value(
    code: &str,
    kind: DisplayNamesType,
    locale: &str,
    fallback: DisplayNamesFallback,
) -> Option<String> {
    let language = code.split('-').next().unwrap_or(code);
    let name = if kind == DisplayNamesType::Language && locale.starts_with("en") {
        english_language_name(language)
    } else {
        None
    };
    name.map(str::to_owned)
        .or_else(|| known_code_name(kind, code))
        .or_else(|| (fallback == DisplayNamesFallback::Code).then(|| code.to_owned()))
}

fn english_language_name(language: &str) -> Option<&'static str> {
    ENGLISH_LANGUAGE_NAMES
        .iter()
        .find(|entry| entry.0 == language)
        .map(|entry| entry.1)
}

fn known_code_name(kind: DisplayNamesType, code: &str) -> Option<String> {
    match kind {
        DisplayNamesType::Currency => quench_intl::CURRENCIES
            .contains(&code)
            .then(|| code.to_owned()),
        DisplayNamesType::Calendar => {
            quench_intl::CalendarId::from_spelling(code).map(|_| code.to_owned())
        }
        DisplayNamesType::Language
        | DisplayNamesType::Region
        | DisplayNamesType::Script
        | DisplayNamesType::DateTimeField => None,
    }
}
