use super::*;
use crate::intl_namespace::OptionValue;

#[quench_macros::ext(IntlNumberResolvedVm)]
impl Vm {
    pub(super) fn intl_number_format_resolved_options(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let this = self.number_format_unwrap_receiver(p, this)?;
        self.with_call_roots([this], |vm| {
            let Some(locale) = vm.hidden_string(this, HiddenSlot::NumberFormatLocale) else {
                return Err(vm.type_error(p, "incompatible NumberFormat receiver".into()));
            };
            let Some(style) = hidden_option::<NumberStyle>(vm, this, HiddenSlot::NumberFormatStyle)
            else {
                return Err(vm.type_error(p, "incompatible NumberFormat receiver".into()));
            };
            let numbering_system = vm
                .hidden_string(this, HiddenSlot::NumberFormatNumberingSystem)
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| quench_intl::default_numbering_system(&locale).into());
            let compact = hidden_option::<Notation>(vm, this, HiddenSlot::NumberFormatNotation)
                == Some(Notation::Compact);
            let mut rows = vec![
                ("locale", OptionValue::Str(locale)),
                ("numberingSystem", OptionValue::Str(numbering_system)),
                ("style", OptionValue::Str(style.name().into())),
            ];
            rows.extend(vm.resolved_style_rows(this, style));
            rows.extend(vm.resolved_digit_rows(this, style, compact));
            rows.extend(vm.resolved_format_rows(this, compact));
            vm.plain_object_from_rows(&rows)
        })
    }

    /// The currency or unit fields a style resolves to.
    fn resolved_style_rows(
        &self,
        this: Value,
        style: NumberStyle,
    ) -> Vec<(&'static str, OptionValue)> {
        if style == NumberStyle::Currency {
            let currency = self
                .hidden_string(this, HiddenSlot::NumberFormatCurrency)
                .unwrap_or_default();
            let display = hidden_option(self, this, HiddenSlot::NumberFormatCurrencyDisplay)
                .unwrap_or(CurrencyDisplay::Symbol);
            let sign = hidden_option(self, this, HiddenSlot::NumberFormatCurrencySign)
                .unwrap_or(CurrencySign::Standard);
            vec![
                ("currency", OptionValue::Str(currency)),
                ("currencyDisplay", OptionValue::Str(display.name().into())),
                ("currencySign", OptionValue::Str(sign.name().into())),
            ]
        } else if style == NumberStyle::Unit {
            let unit = self
                .hidden_string(this, HiddenSlot::NumberFormatUnit)
                .unwrap_or_default();
            let display = hidden_option(self, this, HiddenSlot::NumberFormatUnitDisplay)
                .unwrap_or(UnitDisplay::Short);
            vec![
                ("unit", OptionValue::Str(unit)),
                ("unitDisplay", OptionValue::Str(display.name().into())),
            ]
        } else {
            Vec::new()
        }
    }

    /// The integer and fraction digit limits, then the significant digits when they apply.
    fn resolved_digit_rows(
        &self,
        this: Value,
        style: NumberStyle,
        compact: bool,
    ) -> Vec<(&'static str, OptionValue)> {
        let number = |vm: &Self, slot: HiddenSlot, fallback: f64| {
            vm.hidden_value(this, slot)
                .and_then(Value::as_number)
                .unwrap_or(fallback)
        };
        let fraction_default = if style == NumberStyle::Currency {
            CURRENCY_DEFAULT_FRACTION_DIGITS as f64
        } else {
            DECIMAL_DEFAULT_FRACTION_DIGITS as f64
        };
        let mut rows = vec![
            (
                "minimumIntegerDigits",
                OptionValue::Num(number(self, HiddenSlot::NumberFormatMinInteger, 1.0)),
            ),
            (
                "minimumFractionDigits",
                OptionValue::Num(number(self, HiddenSlot::NumberFormatMinFraction, 0.0)),
            ),
            (
                "maximumFractionDigits",
                OptionValue::Num(number(self, HiddenSlot::NumberFormatMaxFraction, fraction_default)),
            ),
        ];
        rows.extend(self.resolved_significant_rows(this, compact));
        rows
    }

    /// The significant digit limits, shown for compact notation or when the options set them.
    fn resolved_significant_rows(
        &self,
        this: Value,
        compact: bool,
    ) -> Vec<(&'static str, OptionValue)> {
        let min_significant = self.hidden_value(this, HiddenSlot::NumberFormatMinSignificant);
        let max_significant = self.hidden_value(this, HiddenSlot::NumberFormatMaxSignificant);
        let has_min = min_significant.is_some_and(|value| !value.is_undefined());
        let has_max = max_significant.is_some_and(|value| !value.is_undefined());
        if !(compact || has_min || has_max) {
            return Vec::new();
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
        vec![
            ("minimumSignificantDigits", OptionValue::Val(minimum)),
            ("maximumSignificantDigits", OptionValue::Val(maximum)),
        ]
    }

    /// The grouping, notation, sign and rounding fields.
    fn resolved_format_rows(
        &mut self,
        this: Value,
        compact: bool,
    ) -> Vec<(&'static str, OptionValue)> {
        let mut rows = self.grouping_and_notation_rows(this, compact);
        rows.extend(self.sign_and_rounding_rows(this));
        rows
    }

    /// The grouping and notation fields, with the compact display where the notation is compact.
    fn grouping_and_notation_rows(
        &mut self,
        this: Value,
        compact: bool,
    ) -> Vec<(&'static str, OptionValue)> {
        let grouping = self
            .hidden_value(this, HiddenSlot::NumberFormatGrouping)
            .unwrap_or_else(|| self.allocate_string("auto".into()));
        let notation =
            hidden_option(self, this, HiddenSlot::NumberFormatNotation).unwrap_or(Notation::Standard);
        let mut rows = vec![("useGrouping", OptionValue::Val(grouping))];
        rows.push(("notation", OptionValue::Str(notation.name().into())));
        if compact {
            let display = hidden_option(self, this, HiddenSlot::NumberFormatCompactDisplay)
                .unwrap_or(CompactDisplay::Short);
            rows.push(("compactDisplay", OptionValue::Str(display.name().into())));
        }
        rows
    }

    /// The sign and rounding fields.
    fn sign_and_rounding_rows(&mut self, this: Value) -> Vec<(&'static str, OptionValue)> {
        let sign_display =
            hidden_option(self, this, HiddenSlot::NumberFormatSignDisplay).unwrap_or(SignDisplay::Auto);
        let increment = self
            .hidden_value(this, HiddenSlot::NumberFormatRoundingIncrement)
            .unwrap_or_else(|| Value::number(1.0));
        let mode = hidden_option(self, this, HiddenSlot::NumberFormatRoundingMode)
            .unwrap_or(RoundingMode::HalfExpand);
        let priority = hidden_option(self, this, HiddenSlot::NumberFormatRoundingPriority)
            .unwrap_or(RoundingPriority::Auto);
        let trailing_zero = hidden_option(self, this, HiddenSlot::NumberFormatTrailingZero)
            .unwrap_or(TrailingZeroDisplay::Auto);
        vec![
            ("signDisplay", OptionValue::Str(sign_display.name().into())),
            ("roundingIncrement", OptionValue::Val(increment)),
            ("roundingMode", OptionValue::Str(mode.name().into())),
            ("roundingPriority", OptionValue::Str(priority.name().into())),
            (
                "trailingZeroDisplay",
                OptionValue::Str(trailing_zero.name().into()),
            ),
        ]
    }
}
