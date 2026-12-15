use super::*;

mod fields;
mod rules;

use crate::option_read::{parse_option_value, read_option};
use rules::IntlNumberOptionsRulesVm;

/// The largest `minimumIntegerDigits` and the largest `maximumSignificantDigits` ECMA-402 allows
/// for integers; both read the same bound from the spec.
const NUMBER_FORMAT_MAX_INTEGER_DIGITS: f64 = 21.0;
/// The largest `roundingIncrement`.
const ROUNDING_INCREMENT_MAXIMUM: f64 = 5000.0;
/// The `roundingIncrement` values the spec allows.
const ROUNDING_INCREMENTS: &[usize] = &[
    1, 2, 5, 10, 20, 25, 50, 100, 200, 250, 500, 1000, 2000, 2500, 5000,
];
/// The length of an ISO 4217 currency code.
const ISO_CURRENCY_CODE_LENGTH: usize = 3;
/// The maximum fraction digits of a currency whose notation is not `standard`.
const NON_STANDARD_CURRENCY_MAX_FRACTION: usize = 3;
/// Parses `value` as the option variant `key` names and stores it in `slot`.
fn store_option_value<T: OptionEnum>(
    vm: &mut Vm,
    p: &ResidualProgram,
    value: Value,
    key: &str,
    slot: &mut T,
) -> Result<(), JsError> {
    *slot = parse_option_value(vm, p, value, key)?;
    Ok(())
}

/// The options as they are read, with the two flags the defaulting rules consult.
struct NumberOptionsDraft {
    options: NumberFormatOptions,
    grouping_explicit: bool,
    minimum_fraction_set: bool,
}

#[quench_macros::ext(IntlNumberOptionsVm)]
impl Vm {
    fn number_format_options(
        &mut self,
        p: &ResidualProgram,
        options: Option<Value>,
    ) -> Result<NumberFormatOptions, JsError> {
        let Some(options) = options.filter(|value| !value.is_undefined()) else {
            return Ok(NumberFormatOptions::defaults());
        };
        if options.is_null() {
            return Err(self.type_error(p, "options must not be null".into()));
        }
        let options = self.box_object(options)?;
        self.with_call_roots([options], |vm| {
            let mut draft = NumberOptionsDraft {
                options: NumberFormatOptions::defaults(),
                grouping_explicit: false,
                minimum_fraction_set: false,
            };
            for key in quench_intl::NUMBER_FORMAT_OPTION_KEYS {
                let value = read_option(vm, p, options, key)?;
                if value.is_undefined() {
                    continue;
                }
                vm.read_number_option(p, key, value, &mut draft)?;
            }
            vm.finish_number_options(p, draft)
        })
    }

    /// Reads one option by its group: the string options, the code options, grouping, or the digit
    /// bounds. An unknown key is ignored.
    fn read_number_option(
        &mut self,
        p: &ResidualProgram,
        key: &str,
        value: Value,
        draft: &mut NumberOptionsDraft,
    ) -> Result<(), JsError> {
        let options = &mut draft.options;
        match key {
            "localeMatcher" => parse_option_value::<LocaleMatcher>(self, p, value, key).map(|_| ()),
            "style" => store_option_value(self, p, value, key, &mut options.style),
            "currencyDisplay" => {
                store_option_value(self, p, value, key, &mut options.currency_display)
            }
            "currencySign" => store_option_value(self, p, value, key, &mut options.currency_sign),
            "notation" => store_option_value(self, p, value, key, &mut options.notation),
            "compactDisplay" => {
                store_option_value(self, p, value, key, &mut options.compact_display)
            }
            _ => self.read_number_option_rest(p, key, value, draft),
        }
    }

    /// Reads the number options past the display and notation ones: the unit and sign displays, the
    /// rounding, the codes and the grouping. Any other key is a digit option.
    fn read_number_option_rest(
        &mut self,
        p: &ResidualProgram,
        key: &str,
        value: Value,
        draft: &mut NumberOptionsDraft,
    ) -> Result<(), JsError> {
        let options = &mut draft.options;
        match key {
            "unitDisplay" => store_option_value(self, p, value, key, &mut options.unit_display),
            "signDisplay" => store_option_value(self, p, value, key, &mut options.sign_display),
            "roundingPriority" => {
                store_option_value(self, p, value, key, &mut options.rounding_priority)
            }
            "trailingZeroDisplay" => {
                store_option_value(self, p, value, key, &mut options.trailing_zero_display)
            }
            "roundingMode" => self.read_rounding_mode_option(p, value, draft),
            "currency" | "numberingSystem" | "unit" => self.read_code_option(p, key, value, draft),
            "useGrouping" => self.read_grouping_option(p, value, draft),
            _ => self.read_digit_option(p, key, value, draft),
        }
    }

    fn read_rounding_mode_option(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        draft: &mut NumberOptionsDraft,
    ) -> Result<(), JsError> {
        draft.options.rounding_mode = parse_option_value(self, p, value, "roundingMode")?;
        Ok(())
    }

    fn read_code_option(
        &mut self,
        p: &ResidualProgram,
        key: &str,
        value: Value,
        draft: &mut NumberOptionsDraft,
    ) -> Result<(), JsError> {
        match key {
            "currency" => self.read_currency_option(p, value, draft),
            "numberingSystem" => self.read_numbering_system_option(p, value, draft),
            "unit" => self.read_unit_option(p, value, draft),
            _ => Ok(()),
        }
    }

    fn read_currency_option(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        draft: &mut NumberOptionsDraft,
    ) -> Result<(), JsError> {
        let value = self.to_string(p, value)?.to_ascii_uppercase();
        if value.len() != ISO_CURRENCY_CODE_LENGTH
            || !value.bytes().all(|byte| byte.is_ascii_alphabetic())
        {
            return Err(self.range_error(p, "invalid currency".into()));
        }
        draft.options.currency = Some(value);
        Ok(())
    }

    fn read_numbering_system_option(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        draft: &mut NumberOptionsDraft,
    ) -> Result<(), JsError> {
        let value = self.to_string(p, value)?.to_ascii_lowercase();
        if !quench_intl::valid_unicode_type(&value) {
            return Err(self.range_error(p, "invalid numberingSystem".into()));
        }
        draft.options.numbering_system = quench_intl::NUMBERING_SYSTEMS
            .contains(&value.as_str())
            .then_some(value);
        Ok(())
    }

    fn read_unit_option(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        draft: &mut NumberOptionsDraft,
    ) -> Result<(), JsError> {
        let value = self.to_string(p, value)?;
        if value.is_empty()
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return Err(self.range_error(p, "invalid unit".into()));
        }
        draft.options.unit = Some(value);
        Ok(())
    }

    fn read_grouping_option(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        draft: &mut NumberOptionsDraft,
    ) -> Result<(), JsError> {
        draft.options.grouping_mode = if value.is_undefined() {
            "auto".into()
        } else if let Some(boolean) = value.as_bool() {
            draft.grouping_explicit = true;
            draft.options.grouping_boolean = (!boolean).then_some(false);
            if boolean { "always" } else { "false" }.into()
        } else if value.is_null() || value.as_number() == Some(0.0) {
            draft.grouping_explicit = true;
            draft.options.grouping_boolean = Some(false);
            "false".into()
        } else {
            self.grouping_text_mode(p, value, draft)?
        };
        if !matches!(
            draft.options.grouping_mode.as_str(),
            "auto" | "min2" | "always" | "false"
        ) {
            return Err(self.range_error(p, "invalid useGrouping".into()));
        }
        Ok(())
    }

    /// The grouping option's text forms (`"true"`, `""`, `"auto"`, ...), other than a boolean.
    fn grouping_text_mode(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        draft: &mut NumberOptionsDraft,
    ) -> Result<String, JsError> {
        let text = self.to_string(p, value)?;
        Ok(match text.as_str() {
            "true" | "false" => {
                draft.grouping_explicit = true;
                "auto".into()
            }
            "" => {
                draft.grouping_explicit = true;
                draft.options.grouping_boolean = Some(false);
                "false".into()
            }
            "auto" | "min2" | "always" => {
                draft.grouping_explicit = true;
                text
            }
            _ => return Err(self.range_error(p, "invalid useGrouping".into())),
        })
    }

    fn read_digit_option(
        &mut self,
        p: &ResidualProgram,
        key: &str,
        value: Value,
        draft: &mut NumberOptionsDraft,
    ) -> Result<(), JsError> {
        match key {
            "minimumIntegerDigits" => {
                draft.options.minimum_integer_digits = self.number_format_option_integer(
                    p,
                    value,
                    1.0,
                    NUMBER_FORMAT_MAX_INTEGER_DIGITS,
                    "minimumIntegerDigits",
                )? as usize;
                Ok(())
            }
            "minimumFractionDigits" | "maximumFractionDigits" => {
                self.read_fraction_digit_option(p, key, value, draft)
            }
            "minimumSignificantDigits" | "maximumSignificantDigits" => {
                self.read_significant_digit_option(p, key, value, draft)
            }
            "roundingIncrement" => self.read_rounding_increment(p, value, draft),
            _ => Ok(()),
        }
    }

    fn read_fraction_digit_option(
        &mut self,
        p: &ResidualProgram,
        key: &str,
        value: Value,
        draft: &mut NumberOptionsDraft,
    ) -> Result<(), JsError> {
        if key == "minimumFractionDigits" {
            draft.minimum_fraction_set = true;
            draft.options.minimum_fraction_digits = self.number_format_option_integer(
                p,
                value,
                0.0,
                NUMBER_FORMAT_MAX_FRACTION_DIGITS,
                "minimumFractionDigits",
            )? as usize;
        } else {
            draft.options.maximum_fraction_digits = Some(self.number_format_option_integer(
                p,
                value,
                0.0,
                NUMBER_FORMAT_MAX_FRACTION_DIGITS,
                "maximumFractionDigits",
            )? as usize);
        }
        Ok(())
    }

    fn read_significant_digit_option(
        &mut self,
        p: &ResidualProgram,
        key: &str,
        value: Value,
        draft: &mut NumberOptionsDraft,
    ) -> Result<(), JsError> {
        let digits = Some(self.number_format_option_integer(
            p,
            value,
            1.0,
            NUMBER_FORMAT_MAX_SIGNIFICANT_DIGITS,
            if key == "minimumSignificantDigits" {
                "minimumSignificantDigits"
            } else {
                "maximumSignificantDigits"
            },
        )? as usize);
        if key == "minimumSignificantDigits" {
            draft.options.minimum_significant_digits = digits;
        } else {
            draft.options.maximum_significant_digits = digits;
        }
        Ok(())
    }

    fn read_rounding_increment(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        draft: &mut NumberOptionsDraft,
    ) -> Result<(), JsError> {
        draft.options.rounding_increment = self.number_format_option_integer(
            p,
            value,
            1.0,
            ROUNDING_INCREMENT_MAXIMUM,
            "roundingIncrement",
        )? as usize;
        if !ROUNDING_INCREMENTS.contains(&draft.options.rounding_increment) {
            return Err(self.range_error(p, "invalid roundingIncrement".into()));
        }
        Ok(())
    }

    fn number_format_option_integer(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        minimum: f64,
        maximum: f64,
        name: &str,
    ) -> Result<u32, JsError> {
        let number = self.to_number(p, value)?;
        let integer = number.trunc();
        if !integer.is_finite() || number.fract() != 0.0 || integer < minimum || integer > maximum {
            return Err(self.range_error(p, format!("invalid {name}")));
        }
        Ok(integer as u32)
    }
}
