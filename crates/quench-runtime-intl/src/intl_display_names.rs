use crate::intl_namespace::OptionValue;
use crate::intl_number::ISO_CURRENCY_CODE_LENGTH;
use crate::intl_number::intl_slot_option;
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

pub(crate) use quench_intl::{REGION_DIGIT_LENGTH, SHORT_LANGUAGE_LENGTHS, is_region_shape};

pub(crate) const ALPHA2_LENGTH: usize = 2;
pub(crate) const SCRIPT_CODE_LENGTH: usize = 4;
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
        self.realm
            .intrinsics
            .set_intl(global, IntlIntrinsic::DisplayNamesConstructor, constructor);
        self.realm
            .intrinsics
            .set_intl(global, IntlIntrinsic::DisplayNamesPrototype, prototype);
        self.set_builtin_function_name(constructor, "DisplayNames")?;
        self.link_frozen_constructor(constructor, prototype)?;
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
        self.construct_intl_instance(
            p,
            args,
            new_target,
            Native::IntlDisplayNames,
            |vm, prototype| {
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
            },
        )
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
        self.with_slots_checked(
            p,
            this,
            (DISPLAY_NAMES_LOCALE_SLOT, "DisplayNames"),
            |vm, locale| vm.display_name_of(p, this, args, &locale),
        )
    }

    fn display_name_of(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        locale: &str,
    ) -> Result<Value, JsError> {
        let code = self.to_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let kind = intl_slot_option::<DisplayNamesType>(
            self,
            p,
            this,
            DISPLAY_NAMES_TYPE_SLOT,
            "DisplayNames",
        )?;
        if !valid_display_name_code(&code, kind) {
            return Err(self.range_error(p, "invalid code".into()));
        }
        let fallback = intl_slot_option::<DisplayNamesFallback>(
            self,
            p,
            this,
            DISPLAY_NAMES_FALLBACK_SLOT,
            "DisplayNames",
        )?;
        Ok(display_name_value(&code, kind, locale, fallback)
            .map_or(Value::UNDEFINED, |name| self.allocate_string(name.into())))
    }

    pub(super) fn intl_display_names_resolved_options(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.with_slots_checked(
            p,
            this,
            (DISPLAY_NAMES_LOCALE_SLOT, "DisplayNames"),
            |vm, locale| {
                let (style, display_type, fallback, language_display) =
                    display_names_options(vm, p, this)?;
                vm.plain_object_from_rows(&[
                    ("locale", OptionValue::Str(locale)),
                    ("style", OptionValue::Str(style.name().into())),
                    ("type", OptionValue::Str(display_type.name().into())),
                    ("fallback", OptionValue::Str(fallback.name().into())),
                    (
                        "languageDisplay",
                        OptionValue::Str(language_display.name().into()),
                    ),
                ])
            },
        )
    }
}

/// The style, type, fallback and language display a DisplayNames object was made with, read from its slots.
fn display_names_options(
    vm: &mut Vm,
    p: &ResidualProgram,
    this: Value,
) -> Result<
    (
        DisplayNamesStyle,
        DisplayNamesType,
        DisplayNamesFallback,
        LanguageDisplay,
    ),
    JsError,
> {
    let style = intl_slot_option::<DisplayNamesStyle>(
        vm,
        p,
        this,
        DISPLAY_NAMES_STYLE_SLOT,
        "DisplayNames",
    )?;
    let display_type =
        intl_slot_option::<DisplayNamesType>(vm, p, this, DISPLAY_NAMES_TYPE_SLOT, "DisplayNames")?;
    let fallback = intl_slot_option::<DisplayNamesFallback>(
        vm,
        p,
        this,
        DISPLAY_NAMES_FALLBACK_SLOT,
        "DisplayNames",
    )?;
    let language_display = intl_slot_option::<LanguageDisplay>(
        vm,
        p,
        this,
        DISPLAY_NAMES_LANGUAGE_DISPLAY_SLOT,
        "DisplayNames",
    )?;
    Ok((style, display_type, fallback, language_display))
}

fn valid_display_name_code(code: &str, kind: DisplayNamesType) -> bool {
    match kind {
        DisplayNamesType::Language => valid_language_code(code),
        DisplayNamesType::Region => is_region_shape(code),
        DisplayNamesType::Script => valid_alpha_code(code, SCRIPT_CODE_LENGTH),
        DisplayNamesType::Currency => valid_alpha_code(code, ISO_CURRENCY_CODE_LENGTH),
        DisplayNamesType::Calendar => valid_calendar_code(code),
        DisplayNamesType::DateTimeField => DATE_TIME_FIELDS.contains(&code),
    }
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

pub(crate) fn valid_language_subtag(language: &str) -> bool {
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
    } else if is_region_shape(part) {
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
