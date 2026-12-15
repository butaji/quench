mod options;
mod resolved;
pub(crate) mod select;

use options::IntlPluralRulesOptionsVm;
pub(crate) use resolved::IntlPluralRulesResolvedVm;
pub(crate) use select::IntlPluralRulesSelectVm;

use crate::intl_prelude::*;
use quench_runtime::units::DECIMAL_RADIX;
use quench_temporal::{OptionEnum, RoundingMode, option_enum};

option_enum! {
    /// The category family a plural rule selects from.
    pub(super) enum PluralType {
        Cardinal = ["cardinal"],
        Ordinal = ["ordinal"],
    }
}

option_enum! {
    /// How a number is written before its plural category is chosen.
    pub(super) enum PluralNotation {
        Standard = ["standard"],
        Compact = ["compact"],
        Scientific = ["scientific"],
        Engineering = ["engineering"],
    }
}

option_enum! {
    /// The compact form a compact plural operand reads as.
    pub(super) enum PluralCompactDisplay {
        Short = ["short"],
        Long = ["long"],
    }
}

option_enum! {
    /// Which of the rounding precisions wins when significant and fraction digits both apply.
    pub(super) enum PluralRoundingPriority {
        Auto = ["auto"],
        MorePrecision = ["morePrecision"],
        LessPrecision = ["lessPrecision"],
    }
}

option_enum! {
    /// Whether a trailing zero of an integer-valued significant result is shown.
    pub(super) enum PluralTrailingZeroDisplay {
        Auto = ["auto"],
        StripIfInteger = ["stripIfInteger"],
    }
}

const DEFAULT_PLURAL_RULES_LOCALE: &str = "en-US";
const PLURAL_RULES_LOCALE_SLOT: &str = "\0quench:intl-plural-rules-locale";
const PLURAL_RULES_TYPE_SLOT: &str = "\0quench:intl-plural-rules-type";
const PLURAL_RULES_NOTATION_SLOT: &str = "\0quench:intl-plural-rules-notation";
const PLURAL_RULES_COMPACT_DISPLAY_SLOT: &str = "\0quench:intl-plural-rules-compact-display";
const PLURAL_RULES_MIN_INTEGER_SLOT: &str = "\0quench:intl-plural-rules-minimum-integer";
const PLURAL_RULES_MIN_FRACTION_SLOT: &str = "\0quench:intl-plural-rules-minimum-fraction";
const PLURAL_RULES_MAX_FRACTION_SLOT: &str = "\0quench:intl-plural-rules-maximum-fraction";
const PLURAL_RULES_MIN_SIGNIFICANT_SLOT: &str = "\0quench:intl-plural-rules-minimum-significant";
const PLURAL_RULES_MAX_SIGNIFICANT_SLOT: &str = "\0quench:intl-plural-rules-maximum-significant";
const PLURAL_RULES_ROUNDING_INCREMENT_SLOT: &str = "\0quench:intl-plural-rules-rounding-increment";
const PLURAL_RULES_ROUNDING_MODE_SLOT: &str = "\0quench:intl-plural-rules-rounding-mode";
const PLURAL_RULES_ROUNDING_PRIORITY_SLOT: &str = "\0quench:intl-plural-rules-rounding-priority";
const PLURAL_RULES_TRAILING_ZERO_SLOT: &str = "\0quench:intl-plural-rules-trailing-zero";
const DEFAULT_MINIMUM_INTEGER_DIGITS: usize = 1;
const MAXIMUM_INTEGER_DIGITS: usize = 21;
const DEFAULT_MINIMUM_FRACTION_DIGITS: usize = 0;
const DEFAULT_MAXIMUM_FRACTION_DIGITS: usize = 3;
const MAXIMUM_FRACTION_DIGITS: usize = 100;
const MINIMUM_SIGNIFICANT_DIGITS: usize = 1;
const MAXIMUM_SIGNIFICANT_DIGITS: usize = 21;
const DEFAULT_ROUNDING_INCREMENT: usize = 1;
const MAXIMUM_ROUNDING_INCREMENT: usize = 5000;
const DEFAULT_COMPACT_MAXIMUM_SIGNIFICANT_DIGITS: usize = 3;
const COMPACT_EXPONENT_THRESHOLD: f64 = 1000.0;
const COMPACT_EXPONENT_STEP: u16 = 3;
const VALID_ROUNDING_INCREMENTS: &[usize] = &[
    1, 2, 5, 10, 20, 25, 50, 100, 200, 250, 500, 1000, 2000, 2500, 5000,
];

struct PluralRulesOptions {
    rule_type: PluralType,
    notation: PluralNotation,
    compact_display: Option<PluralCompactDisplay>,
    minimum_integer_digits: usize,
    minimum_fraction_digits: usize,
    maximum_fraction_digits: usize,
    minimum_significant_digits: Option<usize>,
    maximum_significant_digits: Option<usize>,
    rounding_increment: usize,
    rounding_mode: RoundingMode,
    rounding_priority: PluralRoundingPriority,
    trailing_zero_display: PluralTrailingZeroDisplay,
}

#[quench_macros::ext(IntlPluralRulesVm)]
impl Vm {
    pub(super) fn install_intl_plural_rules_for_realm(
        &mut self,
        intl: Value,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let constructor = self.native_with_realm(Native::IntlPluralRules, global, global);
        self.set_builtin_function_name(constructor, "PluralRules")?;
        let prototype = self.allocate_object(Self::empty_object(object_prototype));
        self.realm
            .intrinsics
            .intl_plural_rules_prototypes
            .insert(global, prototype);
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        self.set_non_writable_property(constructor, "prototype");
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.install_builtin_to_string_tag(prototype, "Intl.PluralRules")?;
        for (name, native) in [
            ("select", Native::IntlPluralRulesSelect),
            ("selectRange", Native::IntlPluralRulesSelectRange),
            ("resolvedOptions", Native::IntlPluralRulesResolvedOptions),
        ] {
            let method = self.native_with_realm(native, global, global);
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        let supported =
            self.native_with_realm(Native::IntlPluralRulesSupportedLocalesOf, global, global);
        self.set_builtin_function_name(supported, "supportedLocalesOf")?;
        self.set_builtin_value_named(constructor, "supportedLocalesOf", supported)?;
        self.set_builtin_value_named(intl, "PluralRules", constructor)
    }

    pub(super) fn intl_plural_rules_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied().chain([new_target]), |vm| {
            let prototype = vm.intl_instance_prototype(p, new_target, Native::IntlPluralRules)?;
            vm.with_call_roots([prototype], |vm| {
                let locale = vm
                    .canonical_locale_list(p, args.first().copied())?
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| DEFAULT_PLURAL_RULES_LOCALE.into());
                let options = vm.plural_rules_options(p, args.get(1).copied())?;
                let instance = vm.allocate_object(Self::empty_object(prototype));
                vm.store_plural_rules_slots(instance, &locale, &options)?;
                Ok(instance)
            })
        })
    }

    fn store_plural_rules_slots(
        &mut self,
        instance: Value,
        locale: &str,
        options: &PluralRulesOptions,
    ) -> Result<(), JsError> {
        self.store_plural_identity_slots(instance, locale, options)?;
        self.store_plural_digit_slots(instance, options)?;
        self.store_plural_rounding_slots(instance, options)
    }

    fn store_plural_identity_slots(
        &mut self,
        instance: Value,
        locale: &str,
        options: &PluralRulesOptions,
    ) -> Result<(), JsError> {
        self.set_hidden_string(instance, PLURAL_RULES_LOCALE_SLOT, locale)?;
        self.set_hidden_string(instance, PLURAL_RULES_TYPE_SLOT, options.rule_type.name())?;
        self.set_hidden_string(instance, PLURAL_RULES_NOTATION_SLOT, options.notation.name())?;
        self.set_hidden_string(
            instance,
            PLURAL_RULES_COMPACT_DISPLAY_SLOT,
            options.compact_display.map_or("", PluralCompactDisplay::name),
        )
    }

    fn store_plural_digit_slots(
        &mut self,
        instance: Value,
        options: &PluralRulesOptions,
    ) -> Result<(), JsError> {
        for (slot, value) in [
            (
                PLURAL_RULES_MIN_INTEGER_SLOT,
                options.minimum_integer_digits,
            ),
            (
                PLURAL_RULES_MIN_FRACTION_SLOT,
                options.minimum_fraction_digits,
            ),
            (
                PLURAL_RULES_MAX_FRACTION_SLOT,
                options.maximum_fraction_digits,
            ),
            (
                PLURAL_RULES_ROUNDING_INCREMENT_SLOT,
                options.rounding_increment,
            ),
        ] {
            self.set_hidden_value(instance, slot, Value::number(value as f64))?;
        }
        self.store_plural_significant_slots(instance, options)
    }

    fn store_plural_significant_slots(
        &mut self,
        instance: Value,
        options: &PluralRulesOptions,
    ) -> Result<(), JsError> {
        for (slot, value) in [
            (
                PLURAL_RULES_MIN_SIGNIFICANT_SLOT,
                options.minimum_significant_digits,
            ),
            (
                PLURAL_RULES_MAX_SIGNIFICANT_SLOT,
                options.maximum_significant_digits,
            ),
        ] {
            if let Some(value) = value {
                self.set_hidden_value(instance, slot, Value::number(value as f64))?;
            }
        }
        Ok(())
    }

    fn store_plural_rounding_slots(
        &mut self,
        instance: Value,
        options: &PluralRulesOptions,
    ) -> Result<(), JsError> {
        self.set_hidden_string(
            instance,
            PLURAL_RULES_ROUNDING_MODE_SLOT,
            options.rounding_mode.name(),
        )?;
        self.set_hidden_string(
            instance,
            PLURAL_RULES_ROUNDING_PRIORITY_SLOT,
            options.rounding_priority.name(),
        )?;
        self.set_hidden_string(
            instance,
            PLURAL_RULES_TRAILING_ZERO_SLOT,
            options.trailing_zero_display.name(),
        )
    }

    fn round_plural_rules_number(&self, this: Value, number: f64) -> String {
        if !number.is_finite() {
            return number.to_string();
        }
        let notation = self.plural_slot(this, PLURAL_RULES_NOTATION_SLOT, PluralNotation::Standard);
        let maximum_significant = self
            .hidden_value(this, PLURAL_RULES_MAX_SIGNIFICANT_SLOT)
            .and_then(Value::as_number)
            .map(|value| value as usize)
            .or_else(|| {
                (notation == PluralNotation::Compact).then_some(DEFAULT_COMPACT_MAXIMUM_SIGNIFICANT_DIGITS)
            });
        match maximum_significant {
            Some(maximum_significant) => {
                self.round_significant_digits(this, number, maximum_significant)
            }
            None => self.round_fraction_digits(this, number),
        }
    }

    fn round_significant_digits(
        &self,
        this: Value,
        number: f64,
        maximum_significant: usize,
    ) -> String {
        let exponent = if number == 0.0 {
            0
        } else {
            number.abs().log10().floor() as i32
        };
        let precision = maximum_significant as i32 - exponent - 1;
        let mode = self.plural_slot(this, PLURAL_RULES_ROUNDING_MODE_SLOT, RoundingMode::HalfExpand);
        let rounded = crate::intl_number::round_number_at_precision(
            number,
            precision,
            1,
            mode,
            number.is_sign_negative(),
        );
        let minimum_significant = self
            .hidden_value(this, PLURAL_RULES_MIN_SIGNIFICANT_SLOT)
            .and_then(Value::as_number)
            .map_or(MINIMUM_SIGNIFICANT_DIGITS, |value| value as usize);
        if minimum_significant <= 1 {
            return rounded.to_string();
        }
        let visible_fraction_digits =
            self.significant_visible_fraction_digits(this, &rounded, minimum_significant, exponent);
        format!("{rounded:.visible_fraction_digits$}")
    }

    fn significant_visible_fraction_digits(
        &self,
        this: Value,
        rounded: &f64,
        minimum_significant: usize,
        exponent: i32,
    ) -> usize {
        if self.plural_slot(this, PLURAL_RULES_TRAILING_ZERO_SLOT, PluralTrailingZeroDisplay::Auto)
            == PluralTrailingZeroDisplay::StripIfInteger
            && rounded.fract() == 0.0
        {
            return 0;
        }
        (minimum_significant as i32 - exponent - 1)
            .max(0)
            .min(MAXIMUM_FRACTION_DIGITS as i32) as usize
    }

    fn round_fraction_digits(&self, this: Value, number: f64) -> String {
        let max_fraction = self.plural_rules_slot_number(
            this,
            PLURAL_RULES_MAX_FRACTION_SLOT,
            DEFAULT_MAXIMUM_FRACTION_DIGITS,
        );
        let increment =
            self.plural_rules_slot_number(this, PLURAL_RULES_ROUNDING_INCREMENT_SLOT, 1);
        let mode = self.plural_slot(this, PLURAL_RULES_ROUNDING_MODE_SLOT, RoundingMode::HalfExpand);
        let rounded = crate::intl_number::round_number_at_precision(
            number,
            max_fraction as i32,
            increment,
            mode,
            number.is_sign_negative(),
        );
        let min_fraction = self.plural_rules_slot_number(
            this,
            PLURAL_RULES_MIN_FRACTION_SLOT,
            DEFAULT_MINIMUM_FRACTION_DIGITS,
        );
        format!("{:.*}", min_fraction.min(max_fraction), rounded)
    }

    /// The variant a plural-rules slot stores, `default` when the slot is missing.
    fn plural_slot<T: OptionEnum>(&self, this: Value, slot: &str, default: T) -> T {
        self.hidden_string(this, slot)
            .and_then(|text| T::from_spelling(&text))
            .unwrap_or(default)
    }

    fn plural_rules_receiver(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<(String, PluralType), JsError> {
        let locale = self
            .hidden_string(this, PLURAL_RULES_LOCALE_SLOT)
            .ok_or_else(|| self.type_error(p, "incompatible Intl.PluralRules receiver".into()))?;
        let rule_type = self.plural_slot(this, PLURAL_RULES_TYPE_SLOT, PluralType::Cardinal);
        Ok((locale, rule_type))
    }

    fn plural_rules_slot_number(&self, this: Value, slot: &str, default: usize) -> usize {
        self.hidden_value(this, slot)
            .and_then(|value| value.as_number())
            .filter(|value| value.is_finite() && *value >= 0.0)
            .map(|value| value as usize)
            .unwrap_or(default)
    }

    fn set_plural_result_property(
        &mut self,
        result: Value,
        name: &str,
        value: Value,
    ) -> Result<(), JsError> {
        let atom = self.intern_atom(name);
        self.set_property(result, atom, value)
    }
}

fn compact_plural_operand(decimal: &str) -> (String, u16) {
    let Ok(number) = decimal.parse::<f64>() else {
        return (decimal.into(), 0);
    };
    if !number.is_finite() || number.abs() < COMPACT_EXPONENT_THRESHOLD {
        return (decimal.into(), 0);
    }
    let exponent =
        (number.abs().log10().floor() as u16 / COMPACT_EXPONENT_STEP) * COMPACT_EXPONENT_STEP;
    let visible_fraction_digits = decimal
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());
    let significand = number / (DECIMAL_RADIX as f64).powi(exponent as i32);
    (format!("{significand:.visible_fraction_digits$}"), exponent)
}
