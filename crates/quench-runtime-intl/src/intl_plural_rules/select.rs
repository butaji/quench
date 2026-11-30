use super::resolved::IntlPluralRulesResolvedVm;
use super::*;

#[quench_macros::ext(IntlPluralRulesSelectVm)]
impl Vm {
    pub(super) fn intl_plural_rules_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::IntlPluralRulesSupportedLocalesOf => {
                self.intl_supported_locales_of(p, args, crate::intl_number::is_supported_locale)
            }
            Native::IntlPluralRulesSelect => self.plural_rules_select(p, this, args),
            Native::IntlPluralRulesSelectRange => self.plural_rules_select_range(p, this, args),
            Native::IntlPluralRulesResolvedOptions => self.plural_rules_resolved_options(p, this),
            _ => Err(JsError("invalid Intl.PluralRules operation".into())),
        }
    }

    fn plural_rules_select(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (locale, rule_type) = self.plural_rules_receiver(p, this)?;
        let input = args.first().copied().unwrap_or(Value::UNDEFINED);
        let number = self.to_number(p, input)?;
        let number = self.round_plural_rules_number(this, number);
        let notation = self
            .hidden_string(this, PLURAL_RULES_NOTATION_SLOT)
            .unwrap_or_else(|| "standard".into());
        let category = if notation == "compact" {
            let (significand, exponent) = compact_plural_operand(&number);
            if exponent == 0 {
                quench_intl::plural_category_decimal(&locale, &rule_type, &significand)
            } else {
                quench_intl::plural_category_compact(&locale, &rule_type, &significand, exponent)
            }
        } else {
            quench_intl::plural_category_decimal(&locale, &rule_type, &number)
        }
        .unwrap_or("other");
        Ok(self.allocate_string(category.into()))
    }

    fn plural_rules_select_range(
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
            quench_intl::plural_category_range_decimal(&locale, &rule_type, &start, &end)
                .unwrap_or("other");
        Ok(self.allocate_string(category.into()))
    }
}
