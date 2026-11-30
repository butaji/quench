use super::*;

struct PluralDigitReads {
    minimum_integer_digits: usize,
    minimum_fraction: Option<usize>,
    maximum_fraction: Option<usize>,
    minimum_significant: Option<usize>,
    maximum_significant: Option<usize>,
    rounding_increment: Option<usize>,
}

struct PluralOptionReads {
    rule_type: String,
    notation: String,
    compact_display: String,
    minimum_integer_digits: usize,
    minimum_fraction: Option<usize>,
    maximum_fraction: Option<usize>,
    minimum_significant: Option<usize>,
    maximum_significant: Option<usize>,
    rounding_increment: Option<usize>,
    rounding_mode: String,
    rounding_priority: String,
    trailing_zero_display: String,
}

#[quench_macros::ext(IntlPluralRulesOptionsVm)]
impl Vm {
    pub(super) fn plural_rules_options(
        &mut self,
        p: &ResidualProgram,
        options: Option<Value>,
    ) -> Result<PluralRulesOptions, JsError> {
        let options = match options.filter(|value| !value.is_undefined()) {
            None => self.allocate_object(Self::empty_object(Value::NULL)),
            Some(value) if value.is_null() => {
                return Err(self.type_error(p, "options must not be null".into()));
            }
            Some(value) => self.box_object(value)?,
        };
        self.with_call_roots([options], |vm| {
            let reads = vm.read_plural_option_values(p, options)?;
            vm.resolve_plural_options(p, reads)
        })
    }

    fn read_plural_option_values(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<PluralOptionReads, JsError> {
        let (rule_type, notation, compact_display) = self.read_plural_format_choices(p, options)?;
        let digits = self.read_plural_digit_options(p, options)?;
        let (rounding_mode, rounding_priority, trailing_zero_display) =
            self.read_plural_rounding_choices(p, options)?;
        Ok(PluralOptionReads {
            rule_type,
            notation,
            compact_display,
            minimum_integer_digits: digits.minimum_integer_digits,
            minimum_fraction: digits.minimum_fraction,
            maximum_fraction: digits.maximum_fraction,
            minimum_significant: digits.minimum_significant,
            maximum_significant: digits.maximum_significant,
            rounding_increment: digits.rounding_increment,
            rounding_mode,
            rounding_priority,
            trailing_zero_display,
        })
    }

    fn read_plural_format_choices(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<(String, String, String), JsError> {
        self.plural_option_choice(
            p,
            options,
            "localeMatcher",
            "best fit",
            PLURAL_LOCALE_MATCHERS,
        )?;
        let rule_type = self.plural_option_choice(p, options, "type", "cardinal", PLURAL_TYPES)?;
        let notation =
            self.plural_option_choice(p, options, "notation", "standard", PLURAL_NOTATIONS)?;
        let compact_display = self.plural_option_choice(
            p,
            options,
            "compactDisplay",
            "short",
            PLURAL_COMPACT_DISPLAYS,
        )?;
        Ok((rule_type, notation, compact_display))
    }

    fn read_plural_digit_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<PluralDigitReads, JsError> {
        let (minimum_integer_digits, minimum_fraction, maximum_fraction) =
            self.read_plural_fraction_options(p, options)?;
        let (minimum_significant, maximum_significant) =
            self.read_plural_significant_options(p, options)?;
        let rounding_increment = self.plural_option_optional_integer(
            p,
            options,
            "roundingIncrement",
            DEFAULT_ROUNDING_INCREMENT,
            MAXIMUM_ROUNDING_INCREMENT,
        )?;
        Ok(PluralDigitReads {
            minimum_integer_digits,
            minimum_fraction,
            maximum_fraction,
            minimum_significant,
            maximum_significant,
            rounding_increment,
        })
    }

    fn read_plural_fraction_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<(usize, Option<usize>, Option<usize>), JsError> {
        let minimum_integer_digits = self.plural_option_integer(
            p,
            options,
            "minimumIntegerDigits",
            DEFAULT_MINIMUM_INTEGER_DIGITS,
            DEFAULT_MINIMUM_INTEGER_DIGITS,
            MAXIMUM_INTEGER_DIGITS,
        )?;
        let minimum_fraction = self.plural_option_optional_integer(
            p,
            options,
            "minimumFractionDigits",
            DEFAULT_MINIMUM_FRACTION_DIGITS,
            MAXIMUM_FRACTION_DIGITS,
        )?;
        let maximum_fraction = self.plural_option_optional_integer(
            p,
            options,
            "maximumFractionDigits",
            DEFAULT_MINIMUM_FRACTION_DIGITS,
            MAXIMUM_FRACTION_DIGITS,
        )?;
        Ok((minimum_integer_digits, minimum_fraction, maximum_fraction))
    }

    fn read_plural_significant_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<(Option<usize>, Option<usize>), JsError> {
        let minimum_significant = self.plural_option_optional_integer(
            p,
            options,
            "minimumSignificantDigits",
            MINIMUM_SIGNIFICANT_DIGITS,
            MAXIMUM_SIGNIFICANT_DIGITS,
        )?;
        let maximum_significant = self.plural_option_optional_integer(
            p,
            options,
            "maximumSignificantDigits",
            MINIMUM_SIGNIFICANT_DIGITS,
            MAXIMUM_SIGNIFICANT_DIGITS,
        )?;
        Ok((minimum_significant, maximum_significant))
    }

    fn read_plural_rounding_choices(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<(String, String, String), JsError> {
        let rounding_mode = self.plural_option_choice(
            p,
            options,
            "roundingMode",
            "halfExpand",
            PLURAL_ROUNDING_MODES,
        )?;
        let rounding_priority = self.plural_option_choice(
            p,
            options,
            "roundingPriority",
            "auto",
            PLURAL_ROUNDING_PRIORITIES,
        )?;
        let trailing_zero_display = self.plural_option_choice(
            p,
            options,
            "trailingZeroDisplay",
            "auto",
            PLURAL_TRAILING_ZERO_DISPLAYS,
        )?;
        Ok((rounding_mode, rounding_priority, trailing_zero_display))
    }

    fn resolve_plural_options(
        &mut self,
        p: &ResidualProgram,
        reads: PluralOptionReads,
    ) -> Result<PluralRulesOptions, JsError> {
        let (minimum_fraction, maximum_fraction, minimum_significant, maximum_significant) =
            self.resolve_plural_digit_limits(p, &reads)?;
        let rounding_increment = reads
            .rounding_increment
            .unwrap_or(DEFAULT_ROUNDING_INCREMENT);
        if !VALID_ROUNDING_INCREMENTS.contains(&rounding_increment) {
            return Err(self.range_error(p, "invalid roundingIncrement".into()));
        }
        let compact_display = if reads.notation == "compact" {
            reads.compact_display
        } else {
            String::new()
        };
        Ok(PluralRulesOptions {
            rule_type: reads.rule_type,
            notation: reads.notation,
            compact_display,
            minimum_integer_digits: reads.minimum_integer_digits,
            minimum_fraction_digits: minimum_fraction,
            maximum_fraction_digits: maximum_fraction,
            minimum_significant_digits: minimum_significant,
            maximum_significant_digits: maximum_significant,
            rounding_increment,
            rounding_mode: reads.rounding_mode,
            rounding_priority: reads.rounding_priority,
            trailing_zero_display: reads.trailing_zero_display,
        })
    }

    fn resolve_plural_digit_limits(
        &mut self,
        p: &ResidualProgram,
        reads: &PluralOptionReads,
    ) -> Result<(usize, usize, Option<usize>, Option<usize>), JsError> {
        let (minimum_fraction, maximum_fraction) = self.resolve_fraction_limits(p, reads)?;
        let (minimum_significant, maximum_significant) =
            self.resolve_significant_limits(p, reads)?;
        Ok((
            minimum_fraction,
            maximum_fraction,
            minimum_significant,
            maximum_significant,
        ))
    }

    fn resolve_fraction_limits(
        &mut self,
        p: &ResidualProgram,
        reads: &PluralOptionReads,
    ) -> Result<(usize, usize), JsError> {
        let minimum_fraction = reads
            .minimum_fraction
            .unwrap_or(DEFAULT_MINIMUM_FRACTION_DIGITS);
        let maximum_fraction = reads
            .maximum_fraction
            .unwrap_or_else(|| DEFAULT_MAXIMUM_FRACTION_DIGITS.max(minimum_fraction));
        if maximum_fraction < minimum_fraction {
            return Err(self.range_error(
                p,
                "maximumFractionDigits is less than minimumFractionDigits".into(),
            ));
        }
        Ok((minimum_fraction, maximum_fraction))
    }

    fn resolve_significant_limits(
        &mut self,
        p: &ResidualProgram,
        reads: &PluralOptionReads,
    ) -> Result<(Option<usize>, Option<usize>), JsError> {
        if reads
            .minimum_significant
            .zip(reads.maximum_significant)
            .is_some_and(|(min, max)| max < min)
        {
            return Err(self.range_error(
                p,
                "maximumSignificantDigits is less than minimumSignificantDigits".into(),
            ));
        }
        if reads.minimum_significant.is_none() && reads.maximum_significant.is_none() {
            return Ok((None, None));
        }
        Ok((
            Some(
                reads
                    .minimum_significant
                    .unwrap_or(MINIMUM_SIGNIFICANT_DIGITS),
            ),
            Some(
                reads
                    .maximum_significant
                    .unwrap_or(MAXIMUM_SIGNIFICANT_DIGITS),
            ),
        ))
    }

    fn plural_option_choice(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        key: &str,
        default: &str,
        allowed: &[&str],
    ) -> Result<String, JsError> {
        let value = self.plural_option_string(p, options, key, default)?;
        validate_plural_option(p, &value, allowed, key)?;
        Ok(value)
    }

    fn plural_option_string(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        key: &str,
        default: &str,
    ) -> Result<String, JsError> {
        let atom = self.intern_atom(key);
        let value = self.get_property(p, options, atom)?;
        if value.is_undefined() {
            Ok(default.into())
        } else {
            self.to_string(p, value)
        }
    }

    fn plural_option_integer(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        key: &str,
        default: usize,
        minimum: usize,
        maximum: usize,
    ) -> Result<usize, JsError> {
        Ok(self
            .plural_option_optional_integer(p, options, key, minimum, maximum)?
            .unwrap_or(default))
    }

    fn plural_option_optional_integer(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        key: &str,
        minimum: usize,
        maximum: usize,
    ) -> Result<Option<usize>, JsError> {
        let atom = self.intern_atom(key);
        let value = self.get_property(p, options, atom)?;
        if value.is_undefined() {
            return Ok(None);
        }
        let number = self.to_number(p, value)?;
        let number = if number.is_nan() { 0.0 } else { number.trunc() };
        if !number.is_finite() || number < minimum as f64 || number > maximum as f64 {
            return Err(self.range_error(p, format!("{key} is outside its permitted range")));
        }
        Ok(Some(number as usize))
    }
}
