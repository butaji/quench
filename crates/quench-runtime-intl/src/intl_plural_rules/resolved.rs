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
        let notation = crate::intl_number::hidden_option(self, this, HiddenSlot::PluralRulesNotation)
            .unwrap_or(PluralNotation::Standard);
        let categories = self.plural_category_array(&locale, rule_type.name());
        let mut rows = vec![
            ("locale", OptionValue::Str(locale)),
            ("type", OptionValue::Str(rule_type.name().into())),
            ("notation", OptionValue::Str(notation.name().into())),
        ];
        rows.extend(self.plural_digit_rows(this));
        rows.push(("pluralCategories", OptionValue::Val(categories)));
        rows.extend(self.resolved_rounding_rows(this));
        if notation == PluralNotation::Compact {
            let display = crate::intl_number::hidden_option(
                self,
                this,
                HiddenSlot::PluralRulesCompactDisplay,
            )
            .unwrap_or(PluralCompactDisplay::Short);
            rows.push(("compactDisplay", OptionValue::Str(display.name().into())));
        }
        self.plain_object_from_rows(&rows)
    }

    /// The array of the plural category names the locale and rule type select.
    fn plural_category_array(&mut self, locale: &str, rule_type: &str) -> Value {
        let categories = quench_intl::plural_categories(locale, rule_type)
            .unwrap_or_else(|| vec!["other"])
            .into_iter()
            .map(|category| self.allocate_string(category.into()))
            .collect::<Vec<_>>();
        self.allocate_array_of(self.proto.array, &categories)
    }

    /// The integer, fraction and significant digit rows of the resolved options.
    fn plural_digit_rows(&self, this: Value) -> Vec<(&'static str, OptionValue)> {
        let minimum_integer = self.plural_rules_slot_number(this, HiddenSlot::PluralRulesMinInteger, 1);
        let minimum_fraction =
            self.plural_rules_slot_number(this, HiddenSlot::PluralRulesMinFraction, 0);
        let maximum_fraction = self.plural_rules_slot_number(
            this,
            HiddenSlot::PluralRulesMaxFraction,
            DEFAULT_MAXIMUM_FRACTION_DIGITS,
        );
        let mut rows = vec![
            ("minimumIntegerDigits", OptionValue::Num(minimum_integer as f64)),
            ("minimumFractionDigits", OptionValue::Num(minimum_fraction as f64)),
            ("maximumFractionDigits", OptionValue::Num(maximum_fraction as f64)),
        ];
        self.push_significant_digit_rows(this, &mut rows);
        rows
    }

    /// Pushes the minimum and maximum significant digit rows, each absent where the options name none.
    fn push_significant_digit_rows(&self, this: Value, rows: &mut Vec<(&'static str, OptionValue)>) {
        for (key, slot) in [
            ("minimumSignificantDigits", HiddenSlot::PluralRulesMinSignificant),
            ("maximumSignificantDigits", HiddenSlot::PluralRulesMaxSignificant),
        ] {
            let value = self.hidden_value(this, slot).map_or(OptionValue::Absent, OptionValue::Val);
            rows.push((key, value));
        }
    }

    /// The rounding rows of the resolved options: increment, mode, priority and trailing zeros.
    fn resolved_rounding_rows(&self, this: Value) -> Vec<(&'static str, OptionValue)> {
        let increment =
            self.plural_rules_slot_number(this, HiddenSlot::PluralRulesRoundingIncrement, 1);
        let mode = crate::intl_number::hidden_option(self, this, HiddenSlot::PluralRulesRoundingMode)
            .unwrap_or(RoundingMode::HalfExpand);
        let priority =
            crate::intl_number::hidden_option(self, this, HiddenSlot::PluralRulesRoundingPriority)
                .unwrap_or(PluralRoundingPriority::Auto);
        let trailing =
            crate::intl_number::hidden_option(self, this, HiddenSlot::PluralRulesTrailingZero)
                .unwrap_or(PluralTrailingZeroDisplay::Auto);
        vec![
            ("roundingIncrement", OptionValue::Num(increment as f64)),
            ("roundingMode", OptionValue::Str(mode.name().into())),
            ("roundingPriority", OptionValue::Str(priority.name().into())),
            ("trailingZeroDisplay", OptionValue::Str(trailing.name().into())),
        ]
    }
}
