//! The cross-option rules of number format options: conflicts, defaults and the bounds they imply.

use super::*;

#[quench_macros::ext(IntlNumberOptionsRulesVm)]
impl Vm {
    /// Applies the spec's cross-option rules once every option has been read.
    fn finish_number_options(
        &mut self,
        p: &ResidualProgram,
        draft: NumberOptionsDraft,
    ) -> Result<NumberFormatOptions, JsError> {
        let NumberOptionsDraft {
            mut options,
            grouping_explicit,
            minimum_fraction_set,
        } = draft;
        self.check_number_option_conflicts(p, &options)?;
        if options.notation == "compact" && !grouping_explicit && options.grouping_mode == "auto" {
            options.grouping_mode = "min2".into();
        }
        if options.style == "currency" || options.style == "percent" {
            self.apply_fraction_defaults(p, &mut options, minimum_fraction_set)?;
        }
        if options.rounding_increment != 1
            && options
                .maximum_fraction_digits
                .is_some_and(|maximum| maximum != options.minimum_fraction_digits)
        {
            return Err(self.range_error(
                p,
                "roundingIncrement requires equal fraction digit bounds".into(),
            ));
        }
        Ok(options)
    }

    fn check_number_option_conflicts(
        &mut self,
        p: &ResidualProgram,
        options: &NumberFormatOptions,
    ) -> Result<(), JsError> {
        if options.style == "currency" && options.currency.is_none() {
            return Err(self.type_error(p, "currency is required".into()));
        }
        if options.style == "unit" && options.unit.is_none() {
            return Err(self.type_error(p, "unit is required".into()));
        }
        self.check_significant_bounds(p, options)?;
        if options
            .unit
            .as_deref()
            .is_some_and(|unit| !valid_number_unit(unit))
        {
            return Err(self.range_error(p, "invalid unit".into()));
        }
        if options.rounding_increment != 1
            && (options.rounding_priority != "auto"
                || options.maximum_significant_digits.is_some()
                || options.minimum_significant_digits.is_some())
        {
            return Err(self.type_error(
                p,
                "roundingIncrement conflicts with precision options".into(),
            ));
        }
        Ok(())
    }

    fn check_significant_bounds(
        &mut self,
        p: &ResidualProgram,
        options: &NumberFormatOptions,
    ) -> Result<(), JsError> {
        if options
            .minimum_significant_digits
            .zip(options.maximum_significant_digits)
            .is_some_and(|(minimum, maximum)| minimum > maximum)
        {
            return Err(self.range_error(
                p,
                "minimumSignificantDigits exceeds maximumSignificantDigits".into(),
            ));
        }
        Ok(())
    }

    /// Fills the fraction digit bounds a currency or percent style leaves unset.
    fn apply_fraction_defaults(
        &mut self,
        p: &ResidualProgram,
        options: &mut NumberFormatOptions,
        minimum_fraction_set: bool,
    ) -> Result<(), JsError> {
        let minimum_default = if options.style == "currency" && options.notation == "standard" {
            quench_intl::currency_fraction_digits(options.currency.as_deref().unwrap_or("USD"))
        } else {
            0
        };
        let maximum_default = if options.notation == "compact" || options.style == "percent" {
            0
        } else if options.style == "currency" && options.notation != "standard" {
            NON_STANDARD_CURRENCY_MAX_FRACTION
        } else {
            minimum_default
        };
        if !minimum_fraction_set {
            options.minimum_fraction_digits = options
                .maximum_fraction_digits
                .map_or(minimum_default, |maximum| minimum_default.min(maximum));
        }
        if options.maximum_fraction_digits.is_none() {
            options.maximum_fraction_digits =
                Some(maximum_default.max(options.minimum_fraction_digits));
        }
        if options
            .maximum_fraction_digits
            .is_some_and(|maximum| maximum < options.minimum_fraction_digits)
        {
            return Err(self.range_error(
                p,
                "maximumFractionDigits is less than minimumFractionDigits".into(),
            ));
        }
        Ok(())
    }
}
