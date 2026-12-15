use super::*;
use crate::intl_namespace::OptionValue;

#[quench_macros::ext(IntlPluralRulesResolvedVm)]
impl Vm {
    pub(super) fn plural_rules_resolved_options(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (locale, rule_type) = self.plural_rules_receiver(p, this)?;
        let notation = crate::intl_number::hidden_option(self, this, PLURAL_RULES_NOTATION_SLOT)
            .unwrap_or(PluralNotation::Standard);
        let minimum_integer = self.plural_rules_slot_number(this, PLURAL_RULES_MIN_INTEGER_SLOT, 1);
        let minimum_fraction =
            self.plural_rules_slot_number(this, PLURAL_RULES_MIN_FRACTION_SLOT, 0);
        let maximum_fraction = self.plural_rules_slot_number(
            this,
            PLURAL_RULES_MAX_FRACTION_SLOT,
            DEFAULT_MAXIMUM_FRACTION_DIGITS,
        );
        let increment =
            self.plural_rules_slot_number(this, PLURAL_RULES_ROUNDING_INCREMENT_SLOT, 1);
        let mode = crate::intl_number::hidden_option(self, this, PLURAL_RULES_ROUNDING_MODE_SLOT)
            .unwrap_or(RoundingMode::HalfExpand);
        let priority =
            crate::intl_number::hidden_option(self, this, PLURAL_RULES_ROUNDING_PRIORITY_SLOT)
                .unwrap_or(PluralRoundingPriority::Auto);
        let trailing =
            crate::intl_number::hidden_option(self, this, PLURAL_RULES_TRAILING_ZERO_SLOT)
                .unwrap_or(PluralTrailingZeroDisplay::Auto);
        let categories = quench_intl::plural_categories(&locale, rule_type.name())
            .unwrap_or_else(|| vec!["other"])
            .into_iter()
            .map(|category| self.allocate_string(category.into()))
            .collect::<Vec<_>>();
        let categories = self.allocate_array_of(self.proto.array, &categories);
        let mut rows = vec![
            ("locale", OptionValue::Str(locale)),
            ("type", OptionValue::Str(rule_type.name().into())),
            ("notation", OptionValue::Str(notation.name().into())),
            ("minimumIntegerDigits", OptionValue::Num(minimum_integer as f64)),
            ("minimumFractionDigits", OptionValue::Num(minimum_fraction as f64)),
            ("maximumFractionDigits", OptionValue::Num(maximum_fraction as f64)),
        ];
        for (key, slot) in [
            ("minimumSignificantDigits", PLURAL_RULES_MIN_SIGNIFICANT_SLOT),
            ("maximumSignificantDigits", PLURAL_RULES_MAX_SIGNIFICANT_SLOT),
        ] {
            let value = self.hidden_value(this, slot).map_or(OptionValue::Absent, OptionValue::Val);
            rows.push((key, value));
        }
        rows.extend([
            ("pluralCategories", OptionValue::Val(categories)),
            ("roundingIncrement", OptionValue::Num(increment as f64)),
            ("roundingMode", OptionValue::Str(mode.name().into())),
            ("roundingPriority", OptionValue::Str(priority.name().into())),
            ("trailingZeroDisplay", OptionValue::Str(trailing.name().into())),
        ]);
        if notation == PluralNotation::Compact {
            let display = crate::intl_number::hidden_option(
                self,
                this,
                PLURAL_RULES_COMPACT_DISPLAY_SLOT,
            )
            .unwrap_or(PluralCompactDisplay::Short);
            rows.push(("compactDisplay", OptionValue::Str(display.name().into())));
        }
        self.plain_object_from_rows(&rows)
    }
}
