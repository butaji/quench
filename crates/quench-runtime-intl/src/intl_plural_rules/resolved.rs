use super::*;

#[quench_macros::ext(IntlPluralRulesResolvedVm)]
impl Vm {
    pub(super) fn plural_rules_resolved_options(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (locale, rule_type) = self.plural_rules_receiver(p, this)?;
        let notation = self.plural_slot(this, PLURAL_RULES_NOTATION_SLOT, PluralNotation::Standard);
        let minimum_fraction =
            self.plural_rules_slot_number(this, PLURAL_RULES_MIN_FRACTION_SLOT, 0);
        let maximum_fraction = self.plural_rules_slot_number(
            this,
            PLURAL_RULES_MAX_FRACTION_SLOT,
            DEFAULT_MAXIMUM_FRACTION_DIGITS,
        );
        let result = self.allocate_object(Self::empty_object(self.proto.object));
        self.store_resolved_identity(result, &locale, rule_type.name(), notation.name())?;
        self.store_resolved_digits(result, this, minimum_fraction, maximum_fraction)?;
        self.store_resolved_categories(result, &locale, rule_type.name())?;
        self.store_resolved_rounding(result, this)?;
        if notation == PluralNotation::Compact {
            self.store_resolved_compact_display(result, this)?;
        }
        Ok(result)
    }

    fn store_resolved_identity(
        &mut self,
        result: Value,
        locale: &str,
        rule_type: &str,
        notation: &str,
    ) -> Result<(), JsError> {
        for (key, value) in [
            ("locale", locale),
            ("type", rule_type),
            ("notation", notation),
        ] {
            let value = self.allocate_string(value.into());
            self.set_plural_result_property(result, key, value)?;
        }
        Ok(())
    }

    fn store_resolved_digits(
        &mut self,
        result: Value,
        this: Value,
        minimum_fraction: usize,
        maximum_fraction: usize,
    ) -> Result<(), JsError> {
        let minimum_integer = self.plural_rules_slot_number(this, PLURAL_RULES_MIN_INTEGER_SLOT, 1);
        for (key, value) in [
            ("minimumIntegerDigits", minimum_integer),
            ("minimumFractionDigits", minimum_fraction),
            ("maximumFractionDigits", maximum_fraction),
        ] {
            self.set_plural_result_property(result, key, Value::number(value as f64))?;
        }
        for (key, slot) in [
            (
                "minimumSignificantDigits",
                PLURAL_RULES_MIN_SIGNIFICANT_SLOT,
            ),
            (
                "maximumSignificantDigits",
                PLURAL_RULES_MAX_SIGNIFICANT_SLOT,
            ),
        ] {
            if let Some(value) = self.hidden_value(this, slot) {
                self.set_plural_result_property(result, key, value)?;
            }
        }
        Ok(())
    }

    fn store_resolved_categories(
        &mut self,
        result: Value,
        locale: &str,
        rule_type: &str,
    ) -> Result<(), JsError> {
        let categories = quench_intl::plural_categories(locale, rule_type)
            .unwrap_or_else(|| vec!["other"])
            .into_iter()
            .map(|category| self.allocate_string(category.into()))
            .collect::<Vec<_>>();
        let categories = self.allocate_array_of(self.proto.array, &categories);
        self.set_plural_result_property(result, "pluralCategories", categories)
    }

    fn store_resolved_rounding(&mut self, result: Value, this: Value) -> Result<(), JsError> {
        let increment =
            self.plural_rules_slot_number(this, PLURAL_RULES_ROUNDING_INCREMENT_SLOT, 1);
        self.set_plural_result_property(
            result,
            "roundingIncrement",
            Value::number(increment as f64),
        )?;
        let mode = self.plural_slot(this, PLURAL_RULES_ROUNDING_MODE_SLOT, RoundingMode::HalfExpand);
        let priority = self.plural_slot(
            this,
            PLURAL_RULES_ROUNDING_PRIORITY_SLOT,
            PluralRoundingPriority::Auto,
        );
        let trailing = self.plural_slot(
            this,
            PLURAL_RULES_TRAILING_ZERO_SLOT,
            PluralTrailingZeroDisplay::Auto,
        );
        for (key, value) in [
            ("roundingMode", mode.name()),
            ("roundingPriority", priority.name()),
            ("trailingZeroDisplay", trailing.name()),
        ] {
            let value = self.allocate_string(value.into());
            self.set_plural_result_property(result, key, value)?;
        }
        Ok(())
    }

    fn store_resolved_compact_display(
        &mut self,
        result: Value,
        this: Value,
    ) -> Result<(), JsError> {
        let display = self.plural_slot(
            this,
            PLURAL_RULES_COMPACT_DISPLAY_SLOT,
            PluralCompactDisplay::Short,
        );
        let display = self.allocate_string(display.name().into());
        self.set_plural_result_property(result, "compactDisplay", display)
    }
}
