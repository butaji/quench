//! The slots an `Intl.NumberFormat` formatter stores at construction: its identity, its display,
//! its digit and its significant-digit options, each as the hidden slot the formatter reads back.
use super::*;

#[quench_macros::ext(IntlNumberStoreVm)]
impl Vm {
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
}
