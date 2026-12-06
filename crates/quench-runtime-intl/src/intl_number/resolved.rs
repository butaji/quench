use super::*;

#[quench_macros::ext(IntlNumberResolvedVm)]
impl Vm {
    pub(super) fn intl_number_format_resolved_options(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let this = self.number_format_unwrap_receiver(p, this)?;
        self.with_call_roots([this], |vm| {
            let Some(locale) = vm.hidden_string(this, NUMBER_FORMAT_LOCALE_SLOT) else {
                return Err(vm.type_error(p, "incompatible NumberFormat receiver".into()));
            };
            let Some(style) = vm.hidden_string(this, NUMBER_FORMAT_STYLE_SLOT) else {
                return Err(vm.type_error(p, "incompatible NumberFormat receiver".into()));
            };
            let result = vm.allocate_object(Self::empty_object(
                vm.realm_object_prototype(vm.core.realm.globals),
            ));
            let locale_value = vm.allocate_string(locale.clone().into());
            vm.set_named(p, result, "locale", locale_value)?;
            let numbering_system = vm
                .hidden_string(this, NUMBER_FORMAT_NUMBERING_SYSTEM_SLOT)
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| quench_intl::default_numbering_system(&locale).into());
            let numbering_system_value = vm.allocate_string(numbering_system.into());
            vm.set_named(p, result, "numberingSystem", numbering_system_value)?;
            let style_value = vm.allocate_string(style.clone().into());
            vm.set_named(p, result, "style", style_value)?;
            vm.resolved_style_fields(p, result, this, &style)?;
            let compact = vm
                .hidden_string(this, NUMBER_FORMAT_NOTATION_SLOT)
                .as_deref()
                == Some("compact");
            vm.resolved_digit_fields(p, result, this, &style, compact)?;
            vm.resolved_format_fields(p, result, this, compact)?;
            Ok(result)
        })
    }

    /// The currency or unit fields a style resolves to.
    fn resolved_style_fields(
        &mut self,
        p: &ResidualProgram,
        result: Value,
        this: Value,
        style: &str,
    ) -> Result<(), JsError> {
        if style == "currency" {
            let currency = self
                .hidden_string(this, NUMBER_FORMAT_CURRENCY_SLOT)
                .unwrap_or_default();
            let currency = self.allocate_string(currency.into());
            self.set_named(p, result, "currency", currency)?;
            let display = self.allocate_string(
                self.hidden_string(this, NUMBER_FORMAT_CURRENCY_DISPLAY_SLOT)
                    .unwrap_or_else(|| "symbol".into())
                    .into(),
            );
            self.set_named(p, result, "currencyDisplay", display)?;
            let sign = self.allocate_string(
                self.hidden_string(this, NUMBER_FORMAT_CURRENCY_SIGN_SLOT)
                    .unwrap_or_else(|| "standard".into())
                    .into(),
            );
            self.set_named(p, result, "currencySign", sign)?;
        }
        if style == "unit" {
            self.resolved_unit_fields(p, result, this)?;
        }
        Ok(())
    }

    /// The unit and unit display fields of a unit style.
    fn resolved_unit_fields(
        &mut self,
        p: &ResidualProgram,
        result: Value,
        this: Value,
    ) -> Result<(), JsError> {
        let unit = self
            .hidden_string(this, NUMBER_FORMAT_UNIT_SLOT)
            .unwrap_or_default();
        let unit = self.allocate_string(unit.into());
        self.set_named(p, result, "unit", unit)?;
        let unit_display = self
            .hidden_string(this, NUMBER_FORMAT_UNIT_DISPLAY_SLOT)
            .unwrap_or_else(|| "short".into());
        let unit_display = self.allocate_string(unit_display.into());
        self.set_named(p, result, "unitDisplay", unit_display)?;
        Ok(())
    }

    /// The integer and fraction digit limits, then the significant digits when they apply.
    fn resolved_digit_fields(
        &mut self,
        p: &ResidualProgram,
        result: Value,
        this: Value,
        style: &str,
        compact: bool,
    ) -> Result<(), JsError> {
        for (name, slot, fallback) in [
            ("minimumIntegerDigits", NUMBER_FORMAT_MIN_INTEGER_SLOT, 1.0),
            (
                "minimumFractionDigits",
                NUMBER_FORMAT_MIN_FRACTION_SLOT,
                0.0,
            ),
        ] {
            let value = self
                .hidden_value(this, slot)
                .and_then(Value::as_number)
                .unwrap_or(fallback);
            self.set_named(p, result, name, Value::number(value))?;
        }
        let fraction_default = if style == "currency" {
            CURRENCY_DEFAULT_FRACTION_DIGITS as f64
        } else {
            DECIMAL_DEFAULT_FRACTION_DIGITS as f64
        };
        let maximum_fraction_digits = self
            .hidden_value(this, NUMBER_FORMAT_MAX_FRACTION_SLOT)
            .and_then(Value::as_number)
            .unwrap_or(fraction_default);
        self.set_named(
            p,
            result,
            "maximumFractionDigits",
            Value::number(maximum_fraction_digits),
        )?;
        self.resolved_significant_fields(p, result, this, compact)
    }

    /// The significant digit limits, shown for compact notation or when the options set them.
    fn resolved_significant_fields(
        &mut self,
        p: &ResidualProgram,
        result: Value,
        this: Value,
        compact: bool,
    ) -> Result<(), JsError> {
        let min_significant = self.hidden_value(this, NUMBER_FORMAT_MIN_SIGNIFICANT_SLOT);
        let max_significant = self.hidden_value(this, NUMBER_FORMAT_MAX_SIGNIFICANT_SLOT);
        let has_min = min_significant.is_some_and(|value| !value.is_undefined());
        let has_max = max_significant.is_some_and(|value| !value.is_undefined());
        if !(compact || has_min || has_max) {
            return Ok(());
        }
        let minimum = min_significant
            .filter(|value| !value.is_undefined())
            .unwrap_or_else(|| Value::number(1.0));
        let maximum = max_significant
            .filter(|value| !value.is_undefined())
            .unwrap_or_else(|| {
                Value::number(if compact {
                    COMPACT_DEFAULT_SIGNIFICANT_DIGITS
                } else {
                    NUMBER_FORMAT_MAX_SIGNIFICANT_DIGITS
                })
            });
        self.set_named(p, result, "minimumSignificantDigits", minimum)?;
        self.set_named(p, result, "maximumSignificantDigits", maximum)?;
        Ok(())
    }

    /// The grouping, notation and sign fields, then the rounding fields.
    fn resolved_format_fields(
        &mut self,
        p: &ResidualProgram,
        result: Value,
        this: Value,
        compact: bool,
    ) -> Result<(), JsError> {
        let grouping = self
            .hidden_value(this, NUMBER_FORMAT_GROUPING_SLOT)
            .unwrap_or_else(|| self.allocate_string("auto".into()));
        self.set_named(p, result, "useGrouping", grouping)?;
        let notation = self
            .hidden_string(this, NUMBER_FORMAT_NOTATION_SLOT)
            .unwrap_or_else(|| "standard".into());
        self.set_intl_string_property(result, "notation", &notation)?;
        if compact {
            let display = self
                .hidden_string(this, NUMBER_FORMAT_COMPACT_DISPLAY_SLOT)
                .unwrap_or_else(|| "short".into());
            self.set_intl_string_property(result, "compactDisplay", &display)?;
        }
        let sign_display = self
            .hidden_string(this, NUMBER_FORMAT_SIGN_DISPLAY_SLOT)
            .unwrap_or_else(|| "auto".into());
        self.set_intl_string_property(result, "signDisplay", &sign_display)?;
        let increment = self
            .hidden_value(this, NUMBER_FORMAT_ROUNDING_INCREMENT_SLOT)
            .unwrap_or_else(|| Value::number(1.0));
        self.set_named(p, result, "roundingIncrement", increment)?;
        self.resolved_rounding_fields(result, this)
    }

    /// The rounding mode, priority and trailing zero display as text fields.
    fn resolved_rounding_fields(&mut self, result: Value, this: Value) -> Result<(), JsError> {
        for (key, slot, default) in [
            (
                "roundingMode",
                NUMBER_FORMAT_ROUNDING_MODE_SLOT,
                "halfExpand",
            ),
            (
                "roundingPriority",
                NUMBER_FORMAT_ROUNDING_PRIORITY_SLOT,
                "auto",
            ),
            (
                "trailingZeroDisplay",
                NUMBER_FORMAT_TRAILING_ZERO_SLOT,
                "auto",
            ),
        ] {
            let text = self
                .hidden_string(this, slot)
                .unwrap_or_else(|| default.into());
            self.set_intl_string_property(result, key, &text)?;
        }
        Ok(())
    }
}
