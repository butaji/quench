use super::super::*;

impl NumberFormatOptions {
    /// The options of `new Intl.NumberFormat()` with no options object.
    pub(super) fn defaults() -> Self {
        Self {
            style: "decimal".into(),
            currency: None,
            numbering_system: None,
            minimum_fraction_digits: 0,
            maximum_fraction_digits: None,
            minimum_significant_digits: None,
            maximum_significant_digits: None,
            unit: None,
            unit_display: "short".into(),
            grouping_mode: "auto".into(),
            grouping_boolean: None,
            minimum_integer_digits: 1,
            sign_display: "auto".into(),
            currency_display: "symbol".into(),
            currency_sign: "standard".into(),
            notation: "standard".into(),
            compact_display: "short".into(),
            rounding_mode: "halfExpand".into(),
            rounding_increment: 1,
            rounding_priority: "auto".into(),
            trailing_zero_display: "auto".into(),
        }
    }
}

/// The string option `key` stores into, if it stores one.
pub(super) fn enum_option_field<'a>(
    options: &'a mut NumberFormatOptions,
    key: &str,
) -> Option<&'a mut String> {
    match key {
        "style" => Some(&mut options.style),
        "currencyDisplay" => Some(&mut options.currency_display),
        "currencySign" => Some(&mut options.currency_sign),
        "notation" => Some(&mut options.notation),
        "compactDisplay" => Some(&mut options.compact_display),
        _ => display_option_field(options, key),
    }
}

pub(super) fn display_option_field<'a>(
    options: &'a mut NumberFormatOptions,
    key: &str,
) -> Option<&'a mut String> {
    match key {
        "unitDisplay" => Some(&mut options.unit_display),
        "signDisplay" => Some(&mut options.sign_display),
        "roundingMode" => Some(&mut options.rounding_mode),
        "roundingPriority" => Some(&mut options.rounding_priority),
        "trailingZeroDisplay" => Some(&mut options.trailing_zero_display),
        _ => None,
    }
}
