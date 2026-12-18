mod options;
mod resolved;
pub(crate) mod select;

use options::IntlPluralRulesOptionsVm;
pub(crate) use resolved::IntlPluralRulesResolvedVm;
pub(crate) use select::IntlPluralRulesSelectVm;

use crate::intl_number::{MAXIMUM_FRACTION_DIGITS, MAXIMUM_ROUNDING_INCREMENT};
use crate::intl_prelude::*;
use quench_runtime::units::DECIMAL_RADIX;
use quench_temporal::{RoundingMode, option_enum};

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
const DEFAULT_MINIMUM_INTEGER_DIGITS: usize = 1;
const MAXIMUM_INTEGER_DIGITS: usize = 21;
const DEFAULT_MINIMUM_FRACTION_DIGITS: usize = 0;
const DEFAULT_MAXIMUM_FRACTION_DIGITS: usize = 3;
const MINIMUM_SIGNIFICANT_DIGITS: usize = 1;
const MAXIMUM_SIGNIFICANT_DIGITS: usize = 21;
const DEFAULT_ROUNDING_INCREMENT: usize = 1;
const DEFAULT_COMPACT_MAXIMUM_SIGNIFICANT_DIGITS: usize = 3;
const COMPACT_EXPONENT_THRESHOLD: f64 = 1000.0;
const COMPACT_EXPONENT_STEP: u16 = 3;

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
        let constructor = self.native_in(Native::IntlPluralRules, global, Some(global));
        self.set_builtin_function_name(constructor, quench_runtime::static_atom!("PluralRules"))?;
        let prototype = self.allocate_object(Self::empty_object(object_prototype));
        self.realm
            .intrinsics
            .set_intl(global, IntlIntrinsic::PluralRulesPrototype, prototype);
        self.link_frozen_constructor(constructor, prototype)?;
        self.install_builtin_to_string_tag(prototype, "Intl.PluralRules")?;
        for (name, native) in [
            (quench_runtime::static_atom!("select"), Native::IntlPluralRulesSelect),
            (quench_runtime::static_atom!("selectRange"), Native::IntlPluralRulesSelectRange),
            (quench_runtime::static_atom!("resolvedOptions"), Native::IntlPluralRulesResolvedOptions),
        ] {
            let method = self.native_in(native, global, Some(global));
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        let supported =
            self.native_in(Native::IntlPluralRulesSupportedLocalesOf, global, Some(global));
        self.set_builtin_function_name(supported, quench_runtime::static_atom!("supportedLocalesOf"))?;
        self.set_builtin_value_named(constructor, quench_runtime::static_atom!("supportedLocalesOf"), supported)?;
        self.set_builtin_value_named(intl, quench_runtime::static_atom!("PluralRules"), constructor)
    }

    pub(super) fn intl_plural_rules_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        self.construct_intl_instance(p, args, new_target, Native::IntlPluralRules, |vm, prototype| {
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
        self.set_hidden_string(instance, HiddenSlot::PluralRulesLocale, locale)?;
        self.set_hidden_string(instance, HiddenSlot::PluralRulesType, options.rule_type.name())?;
        self.set_hidden_string(instance, HiddenSlot::PluralRulesNotation, options.notation.name())?;
        self.set_hidden_string(
            instance,
            HiddenSlot::PluralRulesCompactDisplay,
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
                HiddenSlot::PluralRulesMinInteger,
                options.minimum_integer_digits,
            ),
            (
                HiddenSlot::PluralRulesMinFraction,
                options.minimum_fraction_digits,
            ),
            (
                HiddenSlot::PluralRulesMaxFraction,
                options.maximum_fraction_digits,
            ),
            (
                HiddenSlot::PluralRulesRoundingIncrement,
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
                HiddenSlot::PluralRulesMinSignificant,
                options.minimum_significant_digits,
            ),
            (
                HiddenSlot::PluralRulesMaxSignificant,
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
            HiddenSlot::PluralRulesRoundingMode,
            options.rounding_mode.name(),
        )?;
        self.set_hidden_string(
            instance,
            HiddenSlot::PluralRulesRoundingPriority,
            options.rounding_priority.name(),
        )?;
        self.set_hidden_string(
            instance,
            HiddenSlot::PluralRulesTrailingZero,
            options.trailing_zero_display.name(),
        )
    }

    fn round_plural_rules_number(&self, this: Value, number: f64) -> String {
        if !number.is_finite() {
            return number.to_string();
        }
        let notation = crate::intl_number::hidden_option(self, this, HiddenSlot::PluralRulesNotation).unwrap_or(PluralNotation::Standard);
        let maximum_significant = self
            .hidden_value(this, HiddenSlot::PluralRulesMaxSignificant)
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
        let mode = crate::intl_number::hidden_option(self, this, HiddenSlot::PluralRulesRoundingMode).unwrap_or(RoundingMode::HalfExpand);
        let rounded = crate::intl_number::round_number_at_precision(
            number,
            precision,
            1,
            mode,
            number.is_sign_negative(),
        );
        let minimum_significant = self
            .hidden_value(this, HiddenSlot::PluralRulesMinSignificant)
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
        if crate::intl_number::hidden_option(self, this, HiddenSlot::PluralRulesTrailingZero).unwrap_or(PluralTrailingZeroDisplay::Auto)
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
            HiddenSlot::PluralRulesMaxFraction,
            DEFAULT_MAXIMUM_FRACTION_DIGITS,
        );
        let increment =
            self.plural_rules_slot_number(this, HiddenSlot::PluralRulesRoundingIncrement, 1);
        let mode = crate::intl_number::hidden_option(self, this, HiddenSlot::PluralRulesRoundingMode).unwrap_or(RoundingMode::HalfExpand);
        let rounded = crate::intl_number::round_number_at_precision(
            number,
            max_fraction as i32,
            increment,
            mode,
            number.is_sign_negative(),
        );
        let min_fraction = self.plural_rules_slot_number(
            this,
            HiddenSlot::PluralRulesMinFraction,
            DEFAULT_MINIMUM_FRACTION_DIGITS,
        );
        format!("{:.*}", min_fraction.min(max_fraction), rounded)
    }

    fn plural_rules_receiver(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<(String, PluralType), JsError> {
        let locale = self
            .hidden_string(this, HiddenSlot::PluralRulesLocale)
            .ok_or_else(|| self.type_error(p, "incompatible Intl.PluralRules receiver".into()))?;
        let rule_type = crate::intl_number::hidden_option(self, this, HiddenSlot::PluralRulesType).unwrap_or(PluralType::Cardinal);
        Ok((locale, rule_type))
    }

    fn plural_rules_slot_number(&self, this: Value, slot: HiddenSlot, default: usize) -> usize {
        self.hidden_value(this, slot)
            .and_then(|value| value.as_number())
            .filter(|value| value.is_finite() && *value >= 0.0)
            .map(|value| value as usize)
            .unwrap_or(default)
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
