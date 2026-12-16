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
        self.set_hidden_string(formatter, HiddenSlot::NumberFormatLocale, locale)?;
        self.set_hidden_string(formatter, HiddenSlot::NumberFormatStyle, options.style.name())?;
        let currency = options.currency.as_deref().unwrap_or("");
        self.set_hidden_string(formatter, HiddenSlot::NumberFormatCurrency, currency)?;
        self.set_hidden_string(
            formatter,
            HiddenSlot::NumberFormatNumberingSystem,
            numbering_system,
        )?;
        let unit = options.unit.as_deref().unwrap_or("");
        self.set_hidden_string(formatter, HiddenSlot::NumberFormatUnit, unit)?;
        self.set_hidden_string(
            formatter,
            HiddenSlot::NumberFormatUnitDisplay,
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
            HiddenSlot::NumberFormatSignDisplay,
            options.sign_display.name(),
        )?;
        self.set_hidden_string(
            formatter,
            HiddenSlot::NumberFormatRoundingMode,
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
                HiddenSlot::NumberFormatCurrencyDisplay,
                options.currency_display.name(),
            ),
            (
                HiddenSlot::NumberFormatCurrencySign,
                options.currency_sign.name(),
            ),
            (HiddenSlot::NumberFormatNotation, options.notation.name()),
            (
                HiddenSlot::NumberFormatCompactDisplay,
                options.compact_display.name(),
            ),
            (
                HiddenSlot::NumberFormatGroupingMode,
                options.grouping_mode.as_str(),
            ),
            (
                HiddenSlot::NumberFormatRoundingPriority,
                options.rounding_priority.name(),
            ),
            (
                HiddenSlot::NumberFormatTrailingZero,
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
        self.set_hidden_value(formatter, HiddenSlot::NumberFormatMinFraction, minimum_fraction)?;
        let grouping_value = options.grouping_boolean.map_or_else(
            || self.allocate_string(options.grouping_mode.clone().into()),
            |enabled| if enabled { Value::TRUE } else { Value::FALSE },
        );
        self.set_hidden_value(formatter, HiddenSlot::NumberFormatGrouping, grouping_value)?;
        let minimum_integer = Value::number(options.minimum_integer_digits as f64);
        self.set_hidden_value(formatter, HiddenSlot::NumberFormatMinInteger, minimum_integer)?;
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
            HiddenSlot::NumberFormatMaxSignificant,
            maximum_significant,
        )?;
        let minimum_significant = options
            .minimum_significant_digits
            .map_or(Value::UNDEFINED, |digits| Value::number(digits as f64));
        self.set_hidden_value(
            formatter,
            HiddenSlot::NumberFormatMinSignificant,
            minimum_significant,
        )?;
        let increment = Value::number(options.rounding_increment as f64);
        self.set_hidden_value(formatter, HiddenSlot::NumberFormatRoundingIncrement, increment)?;
        let maximum_fraction = options
            .maximum_fraction_digits
            .map_or(Value::UNDEFINED, |digits| Value::number(digits as f64));
        self.set_hidden_value(formatter, HiddenSlot::NumberFormatMaxFraction, maximum_fraction)?;
        Ok(())
    }
}
