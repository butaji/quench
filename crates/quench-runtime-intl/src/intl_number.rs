use crate::intl_prelude::*;
use quench_intl::{LocaleMatcher, NumberStyle};
use quench_temporal::{OptionEnum, RoundingMode, option_enum};

mod affixes;
mod digits;
mod format;
mod options;
mod parts;
mod range;
mod resolved;

pub(crate) use affixes::*;
pub(crate) use digits::*;
pub(crate) use format::IntlNumberFormatVm;
pub(crate) use options::IntlNumberOptionsVm;
pub(crate) use parts::IntlNumberPartsVm;
pub(crate) use range::IntlNumberRangeVm;
pub(crate) use resolved::IntlNumberResolvedVm;

const DEFAULT_NUMBER_FORMAT_LOCALE: &str = "en-US";
const NUMBER_FORMAT_MAX_FRACTION_DIGITS: f64 = 100.0;
const NUMBER_FORMAT_MAX_SIGNIFICANT_DIGITS: f64 = 21.0;
const NUMBER_FORMAT_LARGE_DECIMAL_THRESHOLD: f64 = 1e21;
const NUMBER_FORMAT_LOCALE_SLOT: &str = "\0quench:intl-number-format-locale";
const NUMBER_FORMAT_STYLE_SLOT: &str = "\0quench:intl-number-format-style";
const NUMBER_FORMAT_CURRENCY_SLOT: &str = "\0quench:intl-number-format-currency";
const NUMBER_FORMAT_NUMBERING_SYSTEM_SLOT: &str = "\0quench:intl-number-format-numbering-system";
const NUMBER_FORMAT_UNIT_SLOT: &str = "\0quench:intl-number-format-unit";
const NUMBER_FORMAT_UNIT_DISPLAY_SLOT: &str = "\0quench:intl-number-format-unit-display";
const NUMBER_FORMAT_GROUPING_SLOT: &str = "\0quench:intl-number-format-use-grouping";
const NUMBER_FORMAT_MIN_INTEGER_SLOT: &str = "\0quench:intl-number-format-min-integer";
const NUMBER_FORMAT_SIGN_DISPLAY_SLOT: &str = "\0quench:intl-number-format-sign-display";
const NUMBER_FORMAT_BOUND_SLOT: &str = "\0quench:intl-number-format-bound";
const NUMBER_FORMAT_MIN_FRACTION_SLOT: &str = "\0quench:intl-number-format-min-fraction";
const NUMBER_FORMAT_MAX_SIGNIFICANT_SLOT: &str = "\0quench:intl-number-format-max-significant";
const NUMBER_FORMAT_MAX_FRACTION_SLOT: &str = "\0quench:intl-number-format-max-fraction";
const NUMBER_FORMAT_ROUNDING_MODE_SLOT: &str = "\0quench:intl-number-format-rounding-mode";
const NUMBER_FORMAT_CURRENCY_DISPLAY_SLOT: &str = "\0quench:intl-number-format-currency-display";
const NUMBER_FORMAT_CURRENCY_SIGN_SLOT: &str = "\0quench:intl-number-format-currency-sign";
const NUMBER_FORMAT_NOTATION_SLOT: &str = "\0quench:intl-number-format-notation";
const NUMBER_FORMAT_COMPACT_DISPLAY_SLOT: &str = "\0quench:intl-number-format-compact-display";
const NUMBER_FORMAT_GROUPING_MODE_SLOT: &str = "\0quench:intl-number-format-grouping-mode";
const NUMBER_FORMAT_ROUNDING_INCREMENT_SLOT: &str =
    "\0quench:intl-number-format-rounding-increment";
const NUMBER_FORMAT_ROUNDING_PRIORITY_SLOT: &str = "\0quench:intl-number-format-rounding-priority";
const NUMBER_FORMAT_TRAILING_ZERO_SLOT: &str = "\0quench:intl-number-format-trailing-zero-display";
const NUMBER_FORMAT_MIN_SIGNIFICANT_SLOT: &str = "\0quench:intl-number-format-min-significant";
/// The fraction digits a decimal style shows when the options leave them unset.
const DECIMAL_DEFAULT_FRACTION_DIGITS: usize = 3;
/// The fraction digits a currency style shows when the options leave them unset.
const CURRENCY_DEFAULT_FRACTION_DIGITS: usize = 2;
/// The significant digits compact notation shows when the options leave them unset.
const COMPACT_DEFAULT_SIGNIFICANT_DIGITS: f64 = 2.0;

option_enum! {
    /// The `currencyDisplay` option: how a currency is written.
    pub(crate) enum CurrencyDisplay {
        Code = ["code"],
        Symbol = ["symbol"],
        NarrowSymbol = ["narrowSymbol"],
        Name = ["name"],
    }
}

option_enum! {
    /// The `currencySign` option: whether a negative currency amount uses parentheses.
    pub(crate) enum CurrencySign {
        Standard = ["standard"],
        Accounting = ["accounting"],
    }
}

option_enum! {
    /// The `notation` option: how a number's magnitude is written.
    pub(crate) enum Notation {
        Standard = ["standard"],
        Scientific = ["scientific"],
        Engineering = ["engineering"],
        Compact = ["compact"],
    }
}

option_enum! {
    /// The `compactDisplay` option: short or long compact suffixes.
    pub(crate) enum CompactDisplay {
        Short = ["short"],
        Long = ["long"],
    }
}

option_enum! {
    /// The `unitDisplay` option: the long, short or narrow unit label.
    pub(crate) enum UnitDisplay {
        Long = ["long"],
        Short = ["short"],
        Narrow = ["narrow"],
    }
}

option_enum! {
    /// The `signDisplay` option: which numbers show a sign.
    pub(crate) enum SignDisplay {
        Auto = ["auto"],
        Never = ["never"],
        Always = ["always"],
        ExceptZero = ["exceptZero"],
        Negative = ["negative"],
    }
}

option_enum! {
    /// The `roundingPriority` option: which of the digit bounds wins when they conflict.
    pub(crate) enum RoundingPriority {
        Auto = ["auto"],
        MorePrecision = ["morePrecision"],
        LessPrecision = ["lessPrecision"],
    }
}

option_enum! {
    /// The `trailingZeroDisplay` option: whether an integer shows its zero fraction.
    pub(crate) enum TrailingZeroDisplay {
        Auto = ["auto"],
        StripIfInteger = ["stripIfInteger"],
    }
}

struct NumberFormatOptions {
    style: NumberStyle,
    currency: Option<String>,
    numbering_system: Option<String>,
    minimum_fraction_digits: usize,
    maximum_fraction_digits: Option<usize>,
    minimum_significant_digits: Option<usize>,
    maximum_significant_digits: Option<usize>,
    unit: Option<String>,
    unit_display: UnitDisplay,
    grouping_mode: String,
    grouping_boolean: Option<bool>,
    minimum_integer_digits: usize,
    sign_display: SignDisplay,
    currency_display: CurrencyDisplay,
    currency_sign: CurrencySign,
    notation: Notation,
    compact_display: CompactDisplay,
    rounding_mode: RoundingMode,
    rounding_increment: usize,
    rounding_priority: RoundingPriority,
    trailing_zero_display: TrailingZeroDisplay,
}

/// The option variant a formatter's hidden slot stores, if the slot holds one of its spellings.
pub(crate) fn hidden_option<T: OptionEnum>(vm: &Vm, object: Value, key: &str) -> Option<T> {
    T::from_spelling(&vm.hidden_string(object, key)?)
}

#[quench_macros::ext(IntlNumberVm)]
impl Vm {
    pub(super) fn intl_format_primitive(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.ensure_intl_intrinsics(p)?;
        let formatter = if args.is_empty() {
            self.default_number_format(p)?
        } else {
            let constructor = self.realm.intrinsics.intl_required(
                self.realm.globals,
                IntlIntrinsic::NumberFormatConstructor,
                "Intl.NumberFormat",
            )?;
            self.construct_value(p, constructor, args)?
        };
        let format_atom = self.intern_atom("format");
        let format = self.get_property(p, formatter, format_atom)?;
        self.call_value(p, format, formatter, &[value])
    }

    /// The realm's `Intl.NumberFormat()` formatter, made on first use and kept in the realm's
    /// intrinsics: its locale and options come from no arguments, so no guest code runs and
    /// the formatter never differs between calls.
    fn default_number_format(&mut self, p: &ResidualProgram) -> Result<Value, JsError> {
        let realm = self.realm.globals;
        if let Some(formatter) = self
            .realm
            .intrinsics
            .intl(realm, IntlIntrinsic::NumberFormatDefault)
        {
            return Ok(formatter);
        }
        let constructor = self.realm.intrinsics.intl_required(
            realm,
            IntlIntrinsic::NumberFormatConstructor,
            "Intl.NumberFormat",
        )?;
        let formatter = self.construct_value(p, constructor, &[])?;
        self.realm
            .intrinsics
            .set_intl(realm, IntlIntrinsic::NumberFormatDefault, formatter);
        Ok(formatter)
    }

    pub(super) fn intl_number_format_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied().chain([new_target]), |vm| {
            let prototype = vm.intl_instance_prototype(p, new_target, Native::IntlNumberFormat)?;
            vm.with_call_roots([prototype], |vm| {
                let mut locale = vm.number_format_locale(p, args.first().copied())?;
                let options = vm.number_format_options(p, args.get(1).copied())?;
                let formatter = vm.allocate_object(Self::empty_object(prototype));
                let numbering_system = resolve_numbering_system(&mut locale, &options);
                vm.store_identity_slots(formatter, &locale, &numbering_system, &options)?;
                vm.store_display_slots(formatter, &options)?;
                vm.store_digit_slots(formatter, &options)?;
                Ok(formatter)
            })
        })
    }

    fn intl_number_format_construct_native(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let native_intl_number_format = self.native_value(Native::IntlNumberFormat);
        self.intl_number_format_construct(p, args, native_intl_number_format)
    }

    /// The locale, style, currency, numbering system and unit slots of a new formatter.
    fn store_identity_slots(
        &mut self,
        formatter: Value,
        locale: &str,
        numbering_system: &str,
        options: &NumberFormatOptions,
    ) -> Result<(), JsError> {
        self.set_hidden_string(formatter, NUMBER_FORMAT_LOCALE_SLOT, locale)?;
        self.set_hidden_string(formatter, NUMBER_FORMAT_STYLE_SLOT, options.style.name())?;
        let currency = options.currency.as_deref().unwrap_or("");
        self.set_hidden_string(formatter, NUMBER_FORMAT_CURRENCY_SLOT, currency)?;
        self.set_hidden_string(
            formatter,
            NUMBER_FORMAT_NUMBERING_SYSTEM_SLOT,
            numbering_system,
        )?;
        let unit = options.unit.as_deref().unwrap_or("");
        self.set_hidden_string(formatter, NUMBER_FORMAT_UNIT_SLOT, unit)?;
        self.set_hidden_string(
            formatter,
            NUMBER_FORMAT_UNIT_DISPLAY_SLOT,
            options.unit_display.name(),
        )?;
        Ok(())
    }

    /// The sign, rounding and display text slots of a new formatter.
    fn store_display_slots(
        &mut self,
        formatter: Value,
        options: &NumberFormatOptions,
    ) -> Result<(), JsError> {
        self.set_hidden_string(
            formatter,
            NUMBER_FORMAT_SIGN_DISPLAY_SLOT,
            options.sign_display.name(),
        )?;
        self.set_hidden_string(
            formatter,
            NUMBER_FORMAT_ROUNDING_MODE_SLOT,
            options.rounding_mode.name(),
        )?;
        self.store_option_name_slots(formatter, options)
    }

    /// The display-option slots that hold one option name each, in slot order.
    fn store_option_name_slots(
        &mut self,
        formatter: Value,
        options: &NumberFormatOptions,
    ) -> Result<(), JsError> {
        for (slot, value) in [
            (
                NUMBER_FORMAT_CURRENCY_DISPLAY_SLOT,
                options.currency_display.name(),
            ),
            (
                NUMBER_FORMAT_CURRENCY_SIGN_SLOT,
                options.currency_sign.name(),
            ),
            (NUMBER_FORMAT_NOTATION_SLOT, options.notation.name()),
            (
                NUMBER_FORMAT_COMPACT_DISPLAY_SLOT,
                options.compact_display.name(),
            ),
            (
                NUMBER_FORMAT_GROUPING_MODE_SLOT,
                options.grouping_mode.as_str(),
            ),
            (
                NUMBER_FORMAT_ROUNDING_PRIORITY_SLOT,
                options.rounding_priority.name(),
            ),
            (
                NUMBER_FORMAT_TRAILING_ZERO_SLOT,
                options.trailing_zero_display.name(),
            ),
        ] {
            self.set_hidden_string(formatter, slot, value)?;
        }
        Ok(())
    }

    /// The fraction, grouping and integer digit slots of a new formatter, then the rest.
    fn store_digit_slots(
        &mut self,
        formatter: Value,
        options: &NumberFormatOptions,
    ) -> Result<(), JsError> {
        let minimum_fraction = Value::number(options.minimum_fraction_digits as f64);
        self.set_hidden_value(formatter, NUMBER_FORMAT_MIN_FRACTION_SLOT, minimum_fraction)?;
        let grouping_value = options.grouping_boolean.map_or_else(
            || self.allocate_string(options.grouping_mode.clone().into()),
            |enabled| if enabled { Value::TRUE } else { Value::FALSE },
        );
        self.set_hidden_value(formatter, NUMBER_FORMAT_GROUPING_SLOT, grouping_value)?;
        let minimum_integer = Value::number(options.minimum_integer_digits as f64);
        self.set_hidden_value(formatter, NUMBER_FORMAT_MIN_INTEGER_SLOT, minimum_integer)?;
        self.store_significant_slots(formatter, options)
    }

    /// The significant digit, rounding increment and maximum fraction slots of a new formatter.
    fn store_significant_slots(
        &mut self,
        formatter: Value,
        options: &NumberFormatOptions,
    ) -> Result<(), JsError> {
        let maximum_significant = options
            .maximum_significant_digits
            .map_or(Value::UNDEFINED, |digits| Value::number(digits as f64));
        self.set_hidden_value(
            formatter,
            NUMBER_FORMAT_MAX_SIGNIFICANT_SLOT,
            maximum_significant,
        )?;
        let minimum_significant = options
            .minimum_significant_digits
            .map_or(Value::UNDEFINED, |digits| Value::number(digits as f64));
        self.set_hidden_value(
            formatter,
            NUMBER_FORMAT_MIN_SIGNIFICANT_SLOT,
            minimum_significant,
        )?;
        let increment = Value::number(options.rounding_increment as f64);
        self.set_hidden_value(formatter, NUMBER_FORMAT_ROUNDING_INCREMENT_SLOT, increment)?;
        let maximum_fraction = options
            .maximum_fraction_digits
            .map_or(Value::UNDEFINED, |digits| Value::number(digits as f64));
        self.set_hidden_value(formatter, NUMBER_FORMAT_MAX_FRACTION_SLOT, maximum_fraction)?;
        Ok(())
    }

    pub(super) fn intl_number_format_call(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied().chain([this]), |vm| {
            if !vm.number_format_legacy_receiver(p, this)? {
                return vm.intl_number_format_construct_native(p, args);
            }
            let Some(symbol) = vm
                .realm
                .intrinsics
                .intl(vm.realm.globals, IntlIntrinsic::NumberFormatFallbackSymbol)
            else {
                return vm.intl_number_format_construct_native(p, args);
            };
            let fallback = vm.get_symbol_property_with_receiver(p, this, symbol, this)?;
            if !fallback.is_undefined() {
                return Ok(this);
            }
            let formatter = vm.intl_number_format_construct_native(p, args)?;
            vm.store_fallback_formatter(this, symbol, formatter)?;
            Ok(this)
        })
    }

    /// Stores a legacy receiver's formatter under the fallback symbol, read-only and hidden.
    fn store_fallback_formatter(
        &mut self,
        this: Value,
        symbol: Value,
        formatter: Value,
    ) -> Result<(), JsError> {
        self.set_symbol_property(this, symbol, formatter)?;
        self.set_property_attributes(
            this,
            PropertyKey::symbol(symbol),
            PropertyAttributes::FROZEN,
        );
        Ok(())
    }

    fn number_format_legacy_receiver(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
    ) -> Result<bool, JsError> {
        if !self.is_object_like(receiver) {
            return Ok(false);
        }
        let constructor = self.realm.intrinsics.intl_required(
            self.realm.globals,
            IntlIntrinsic::NumberFormatConstructor,
            "Intl.NumberFormat",
        )?;
        self.ordinary_has_instance(p, constructor, receiver)
    }

    fn number_format_unwrap_receiver(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots([receiver], |vm| {
            if !vm.is_object_like(receiver) {
                return Err(vm.type_error(p, "incompatible NumberFormat receiver".into()));
            }
            if vm
                .hidden_string(receiver, NUMBER_FORMAT_LOCALE_SLOT)
                .is_some()
                || !vm.number_format_legacy_receiver(p, receiver)?
            {
                return Ok(receiver);
            }
            let symbol = vm.realm.intrinsics.intl_required(
                vm.realm.globals,
                IntlIntrinsic::NumberFormatFallbackSymbol,
                "Intl.NumberFormat fallback symbol",
            )?;
            vm.get_symbol_property_with_receiver(p, receiver, symbol, receiver)
        })
    }

    pub(super) fn intl_number_format_format_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let this = self.number_format_unwrap_receiver(p, this)?;
        self.with_call_roots([this], |vm| {
            if vm.hidden_string(this, NUMBER_FORMAT_LOCALE_SLOT).is_none() {
                return Err(vm.type_error(p, "incompatible NumberFormat receiver".into()));
            }
            if let Some(bound) = vm.hidden_value(this, NUMBER_FORMAT_BOUND_SLOT) {
                return Ok(bound);
            }
            let function = vm.native_with_realm(
                Native::IntlNumberFormatFormat,
                Value::NULL,
                vm.realm.globals,
            );
            let bound = vm.bind_function(p, function, &[this])?;
            vm.override_builtin_function_name(bound, "")?;
            vm.set_hidden_value(this, NUMBER_FORMAT_BOUND_SLOT, bound)?;
            Ok(bound)
        })
    }

    fn number_format_locale(
        &mut self,
        p: &ResidualProgram,
        locales: Option<Value>,
    ) -> Result<String, JsError> {
        Ok(self
            .canonical_locale_list(p, locales)?
            .into_iter()
            .next()
            .map(|locale| sanitize_number_format_locale(&locale))
            .unwrap_or_else(|| DEFAULT_NUMBER_FORMAT_LOCALE.into()))
    }

    pub(super) fn set_intl_string_property(
        &mut self,
        object: Value,
        key: &str,
        value: &str,
    ) -> Result<(), JsError> {
        let atom = self.intern_atom(key);
        let value = self.allocate_string(value.into());
        self.set_property(object, atom, value)
    }

    pub(super) fn set_hidden_string(
        &mut self,
        object: Value,
        key: &str,
        value: &str,
    ) -> Result<(), JsError> {
        let value = self.allocate_string(value.into());
        self.set_hidden_value(object, key, value)
    }

    pub(super) fn set_hidden_value(
        &mut self,
        object: Value,
        key: &str,
        value: Value,
    ) -> Result<(), JsError> {
        let atom = self.intern_atom(key);
        self.set_property(object, atom, value)
    }

    pub(super) fn hidden_value(&self, object: Value, key: &str) -> Option<Value> {
        self.lookup_atom(key)
            .and_then(|atom| self.own_property(object, atom))
    }

    pub(super) fn hidden_string(&self, object: Value, key: &str) -> Option<String> {
        let value = self.hidden_value(object, key)?;
        self.heap_reads()
            .string(value)
            .map(|string| string.to_string())
    }
}

/// The length of a Unicode extension key, such as `nu`.
const NUMBER_UNICODE_KEY_LENGTH: usize = 2;

/// Reads the numbering system from the locale and options, trimming the locale when they differ.
fn resolve_numbering_system(locale: &mut String, options: &NumberFormatOptions) -> String {
    let locale_numbering_system = locale_unicode_keyword(locale, "nu")
        .filter(|value| quench_intl::valid_numbering_system(value));
    let option_numbering_system = options
        .numbering_system
        .clone()
        .filter(|value| quench_intl::valid_numbering_system(value));
    if option_numbering_system
        .as_ref()
        .is_some_and(|option| locale_numbering_system.as_ref() != Some(option))
    {
        *locale = locale
            .split_once("-u-")
            .map_or_else(|| locale.clone(), |(base, _)| base.to_owned());
    }
    option_numbering_system
        .or(locale_numbering_system)
        .unwrap_or_else(|| quench_intl::default_numbering_system(locale.as_str()).into())
}

fn locale_unicode_keyword(locale: &str, key: &str) -> Option<String> {
    let extension = locale.split_once("-u-")?.1;
    let parts = extension.split('-').collect::<Vec<_>>();
    let index = parts.iter().position(|part| *part == key)?;
    let end = parts
        .iter()
        .enumerate()
        .skip(index + 1)
        .find(|(_, part)| part.len() <= NUMBER_UNICODE_KEY_LENGTH)
        .map_or(parts.len(), |(index, _)| index);
    Some(parts[index + 1..end].join("-"))
}

fn sanitize_number_format_locale(locale: &str) -> String {
    let Some((base, extension)) = locale.split_once("-u-") else {
        return locale.to_owned();
    };
    let parts = extension.split('-').collect::<Vec<_>>();
    let numbering = parts.iter().enumerate().find_map(|(index, key)| {
        if *key != "nu" {
            return None;
        }
        let end = parts
            .iter()
            .enumerate()
            .skip(index + 1)
            .find(|(_, part)| part.len() == NUMBER_UNICODE_KEY_LENGTH)
            .map_or(parts.len(), |(index, _)| index);
        let value = parts[index + 1..end].join("-");
        quench_intl::valid_numbering_system(&value).then_some(value)
    });
    numbering.map_or_else(
        || base.to_owned(),
        |numbering| format!("{base}-u-nu-{numbering}"),
    )
}

pub(super) fn is_supported_locale(locale: &str) -> bool {
    !locale
        .split('-')
        .next()
        .is_some_and(|language| language.eq_ignore_ascii_case("zxx"))
}
