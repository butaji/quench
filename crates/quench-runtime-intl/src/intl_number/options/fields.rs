use super::super::*;

impl NumberFormatOptions {
    /// The options of `new Intl.NumberFormat()` with no options object.
    pub(super) fn defaults() -> Self {
        Self {
            style: NumberStyle::Decimal,
            currency: None,
            numbering_system: None,
            minimum_fraction_digits: 0,
            maximum_fraction_digits: None,
            minimum_significant_digits: None,
            maximum_significant_digits: None,
            unit: None,
            unit_display: UnitDisplay::Short,
            grouping_mode: "auto".into(),
            grouping_boolean: None,
            minimum_integer_digits: 1,
            sign_display: SignDisplay::Auto,
            currency_display: CurrencyDisplay::Symbol,
            currency_sign: CurrencySign::Standard,
            notation: Notation::Standard,
            compact_display: CompactDisplay::Short,
            rounding_mode: RoundingMode::HalfExpand,
            rounding_increment: 1,
            rounding_priority: RoundingPriority::Auto,
            trailing_zero_display: TrailingZeroDisplay::Auto,
        }
    }
}
