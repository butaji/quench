use super::resolved::IntlPluralRulesResolvedVm;
use super::*;

#[quench_macros::ext(IntlPluralRulesSelectVm)]
impl Vm {
    pub(super) fn plural_rules_select(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (locale, rule_type) = self.plural_rules_receiver(p, this)?;
        let input = args.first().copied().unwrap_or(Value::UNDEFINED);
        let number = self.to_number(p, input)?;
        let number = self.round_plural_rules_number(this, number);
        let notation = self.plural_slot(this, PLURAL_RULES_NOTATION_SLOT, PluralNotation::Standard);
        let category = if notation == PluralNotation::Compact {
            let (significand, exponent) = compact_plural_operand(&number);
            if exponent == 0 {
                quench_intl::plural_category_decimal(&locale, rule_type.name(), &significand)
            } else {
                quench_intl::plural_category_compact(&locale, rule_type.name(), &significand, exponent)
            }
        } else {
            quench_intl::plural_category_decimal(&locale, rule_type.name(), &number)
        }
        .unwrap_or("other");
        Ok(self.allocate_string(category.into()))
    }

    pub(super) fn plural_rules_select_range(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (locale, rule_type) = self.plural_rules_receiver(p, this)?;
        let start_value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let end_value = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        if start_value.is_undefined() || end_value.is_undefined() {
            return Err(self.type_error(p, "selectRange requires two arguments".into()));
        }
        let start = self.to_number(p, start_value)?;
        let end = self.to_number(p, end_value)?;
        if start.is_nan() || end.is_nan() {
            return Err(self.range_error(p, "selectRange arguments must not be NaN".into()));
        }
        let start = self.round_plural_rules_number(this, start);
        let end = self.round_plural_rules_number(this, end);
        let category =
            quench_intl::plural_category_range_decimal(&locale, rule_type.name(), &start, &end)
                .unwrap_or("other");
        Ok(self.allocate_string(category.into()))
    }
}
