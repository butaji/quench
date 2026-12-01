use super::*;

/// The factor that turns a fraction into a percentage.
const PERCENT_SCALE: f64 = 100.0;
/// The bound a fraction digit count is clamped to after scaling.
const FRACTION_DIGIT_CLAMP: i32 = 100;
/// The magnitude from which German compact notation groups an unscaled integer.
const GERMAN_UNSCALED_COMPACT_THRESHOLD: f64 = 10_000.0;

/// How a number's digits are rounded: where it is rounded to, and how many fraction digits
/// (or significant digits) it keeps at least.
struct DigitPlan {
    use_significant: bool,
    precision: i32,
    minimum: usize,
    increment: usize,
    significant_maximum: Option<usize>,
}

/// The formatter's hidden slots, read once for a format call.
struct FormatSettings {
    minimum_fraction_digits: usize,
    maximum_fraction_digits: Option<usize>,
    rounding_mode: String,
    maximum_significant_digits: Option<usize>,
    minimum_significant_digits: Option<usize>,
    rounding_increment: usize,
    notation: String,
    compact_display: String,
    numbering_system: String,
    grouping_mode: String,
    minimum_integer_digits: usize,
    unit: Option<String>,
    unit_display: String,
    currency: Option<String>,
    currency_display: String,
    currency_sign: String,
    rounding_priority: String,
    sign_display: String,
}

/// The text a non-finite or NaN number formats to, if it is one.
fn special_number_text(number: f64, locale: &str) -> Option<String> {
    if number.is_infinite() {
        return Some(if number.is_sign_negative() {
            "-∞".into()
        } else {
            "∞".into()
        });
    }
    if number.is_nan() {
        return Some(if locale.starts_with("zh") {
            "非數值".into()
        } else {
            "NaN".into()
        });
    }
    None
}

/// The fraction digits a number keeps at most: the option, or the notation's default.
fn fraction_maximum(scaled: f64, style: &str, settings: &FormatSettings) -> usize {
    settings.maximum_fraction_digits.unwrap_or_else(|| {
        if settings.notation == "compact" && settings.maximum_significant_digits.is_none() {
            compact_fraction_digits(scaled)
        } else if style == "currency" {
            CURRENCY_DEFAULT_FRACTION_DIGITS
        } else if style == "percent" {
            0
        } else {
            DECIMAL_DEFAULT_FRACTION_DIGITS
        }
    })
}

/// The fraction digits a significant-digit bound of `digits` stands for, as the maximum and the
/// minimum, after the scaled number's magnitude.
fn significant_fractions(scaled: f64, settings: &FormatSettings, digits: usize) -> (i32, usize) {
    let magnitude = if scaled == 0.0 {
        0
    } else {
        scaled.log10().floor() as i32 + 1
    };
    let maximum = if scaled == 0.0 {
        digits.saturating_sub(1) as i32
    } else {
        (digits as i32 - magnitude).clamp(-FRACTION_DIGIT_CLAMP, FRACTION_DIGIT_CLAMP)
    };
    let minimum_digits = settings.minimum_significant_digits.unwrap_or(1);
    let minimum = if scaled == 0.0 {
        minimum_digits.saturating_sub(1)
    } else {
        (minimum_digits as i32 - magnitude).clamp(0, FRACTION_DIGIT_CLAMP) as usize
    };
    (maximum, minimum)
}

/// The digit bounds of a scaled number under the formatter's significant and fraction settings.
fn digit_plan(scaled: f64, style: &str, settings: &FormatSettings) -> DigitPlan {
    let fraction_maximum = fraction_maximum(scaled, style, settings);
    let significant_maximum = settings.maximum_significant_digits.or_else(|| {
        settings
            .minimum_significant_digits
            .map(|_| NUMBER_FORMAT_MAX_SIGNIFICANT_DIGITS as usize)
    });
    let significant =
        significant_maximum.map(|digits| significant_fractions(scaled, settings, digits));
    let use_significant = match (settings.rounding_priority.as_str(), significant) {
        (_, None) => false,
        ("auto", Some(_)) => true,
        ("morePrecision", Some((significant, _))) => significant > fraction_maximum as i32,
        ("lessPrecision", Some((significant, _))) => significant < fraction_maximum as i32,
        _ => false,
    };
    let (precision, minimum, increment) = match significant {
        Some((maximum, minimum)) if use_significant => (maximum, minimum, 1),
        _ => (
            fraction_maximum as i32,
            settings.minimum_fraction_digits,
            settings.rounding_increment,
        ),
    };
    DigitPlan {
        use_significant,
        precision,
        minimum,
        increment,
        significant_maximum,
    }
}

/// Pads or trims the fraction of a rounded number to its minimum fraction digits.
fn fit_fraction_digits(text: String, minimum: usize) -> String {
    if let Some((integer, fraction)) = text.split_once('.') {
        let fraction_end = fraction
            .trim_end_matches('0')
            .len()
            .max(minimum)
            .min(fraction.len());
        format!("{integer}.{}", &fraction[..fraction_end])
    } else if minimum > 0 {
        format!("{text}.{}", "0".repeat(minimum))
    } else {
        text
    }
}

/// The unit, currency and percent decorations a number's text takes for its style.
fn decorate_number_text(
    text: String,
    style: &str,
    locale: &str,
    settings: &FormatSettings,
) -> String {
    if style == "percent" {
        format!("{text}%")
    } else if style == "unit" {
        format_number_unit_locale(
            &text,
            settings.unit.as_deref().unwrap_or("unit"),
            &settings.unit_display,
            locale,
        )
    } else if style == "currency" {
        format_number_currency(
            &text,
            settings.currency.as_deref(),
            &settings.currency_display,
            locale,
            &settings.currency_sign,
        )
    } else {
        text
    }
}

fn unsigned_text(text: &str) -> String {
    text.trim_start_matches('-')
        .trim_start_matches('(')
        .trim_end_matches(')')
        .to_owned()
}

/// Whether a formatted number's digits are all zero.
fn has_only_zero_digits(text: &str) -> bool {
    let digits = text
        .chars()
        .filter(|character| character.is_ascii_digit())
        .collect::<String>();
    !digits.is_empty() && digits.chars().all(|character| character == '0')
}

/// Whether `signDisplay` drops the sign of a formatted number.
fn strips_sign(sign_display: &str, negative: bool, rounded_zero: bool) -> bool {
    match sign_display {
        "never" => true,
        "negative" => negative && rounded_zero,
        "exceptZero" => rounded_zero && negative,
        _ => false,
    }
}

/// Whether `signDisplay` adds a plus sign to a formatted number.
fn adds_plus(
    sign_display: &str,
    negative: bool,
    nan: bool,
    rounded_zero: bool,
    signed: bool,
) -> bool {
    match sign_display {
        "always" => !negative && !signed,
        "exceptZero" => !nan && !rounded_zero && !negative,
        _ => false,
    }
}

/// The sign a formatted number shows under the `signDisplay` option.
fn apply_sign_display(formatted: String, sign_display: &str) -> String {
    let negative = formatted.starts_with('-') || formatted.starts_with('(');
    let nan = formatted.ends_with("NaN") || formatted == "非數值";
    let rounded_zero = has_only_zero_digits(&formatted);
    if strips_sign(sign_display, negative, rounded_zero) {
        return unsigned_text(&formatted);
    }
    if adds_plus(
        sign_display,
        negative,
        nan,
        rounded_zero,
        formatted.starts_with('+'),
    ) {
        return format!("+{formatted}");
    }
    formatted
}

/// The power of ten a number is scaled by for scientific or engineering notation.
/// The exponent or compact suffix a number's text takes for its notation.
fn notation_text(
    text: String,
    exponent: Option<i32>,
    compact_scale: i32,
    locale: &str,
    compact_display: &str,
) -> String {
    match exponent {
        Some(exponent) => exponent_text(text, exponent, locale),
        None if compact_scale != 0 => {
            format!(
                "{text}{}",
                compact_suffix(compact_scale, locale, compact_display)
            )
        }
        None => text,
    }
}

fn scientific_notation_exponent(notation: &str, absolute: f64) -> Option<i32> {
    match notation {
        "scientific" => Some(scientific_exponent(absolute, false)),
        "engineering" => Some(scientific_exponent(absolute, true)),
        _ => None,
    }
}

/// The number divided by the power of ten its notation names.
fn scaled_magnitude(absolute: f64, exponent: Option<i32>, compact_scale: i32) -> f64 {
    match exponent {
        Some(exponent) => absolute / DECIMAL_BASE.powi(exponent),
        None if compact_scale == 0 => absolute,
        None => absolute / DECIMAL_BASE.powi(compact_scale),
    }
}

/// The scaled number rounded to its digit plan, with its fraction padded or trimmed.
fn rounded_text(
    scaled: f64,
    plan: &DigitPlan,
    settings: &FormatSettings,
    negative: bool,
) -> String {
    let maximum = plan.precision.max(0) as usize;
    let text = if plan.use_significant && scaled.abs() >= NUMBER_FORMAT_LARGE_DECIMAL_THRESHOLD {
        format_significant_integer(
            scaled.abs(),
            plan.significant_maximum
                .unwrap_or(NUMBER_FORMAT_MAX_SIGNIFICANT_DIGITS as usize),
            &settings.rounding_mode,
            negative,
        )
    } else {
        let rounded = round_number_at_precision(
            scaled,
            plan.precision,
            plan.increment,
            &settings.rounding_mode,
            negative,
        );
        format!("{rounded:.maximum$}")
    };
    fit_fraction_digits(text, plan.minimum)
}

/// Groups the integer digits of a number under its notation, as the locale does.
fn group_integer_for_notation(
    integer: String,
    absolute: f64,
    compact_scale: i32,
    locale: &str,
    settings: &FormatSettings,
) -> String {
    let compact_german_unscaled = settings.notation == "compact"
        && locale.starts_with("de")
        && compact_scale == 0
        && absolute >= GERMAN_UNSCALED_COMPACT_THRESHOLD;
    if (settings.notation == "standard" || compact_german_unscaled)
        && should_group_integer(&integer, &settings.grouping_mode)
    {
        group_decimal_integer_locale(&integer, locale)
    } else {
        integer
    }
}

/// The integer and fraction joined with the locale's decimal separator, and the sign.
fn signed_number_text(integer: &str, fraction: &str, negative: bool, locale: &str) -> String {
    let decimal = if uses_comma_decimal(locale) { "," } else { "." };
    let mut text = if fraction.is_empty() {
        integer.to_owned()
    } else {
        format!("{integer}{decimal}{fraction}")
    };
    if negative {
        text.insert(0, '-');
    }
    text
}

/// The text of a number in scientific notation: the exponent after its mantissa.
fn exponent_text(text: String, exponent: i32, locale: &str) -> String {
    let text = if uses_comma_decimal(locale) {
        text.replace('.', ",")
    } else {
        text
    };
    format!("{text}E{exponent}")
}

#[quench_macros::ext(IntlNumberFormatVm)]
impl Vm {
    pub(super) fn intl_number_format_format(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(std::iter::once(this).chain(args.iter().copied()), |vm| {
            let Some(locale) = vm.hidden_string(this, NUMBER_FORMAT_LOCALE_SLOT) else {
                return Err(vm.type_error(p, "incompatible NumberFormat receiver".into()));
            };
            let Some(style) = vm.hidden_string(this, NUMBER_FORMAT_STYLE_SLOT) else {
                return Err(vm.type_error(p, "incompatible NumberFormat receiver".into()));
            };
            let settings = vm.format_settings(this);
            let value = vm.to_primitive(
                p,
                args.first().copied().unwrap_or(Value::UNDEFINED),
                "number",
            )?;
            let formatted = vm.format_numeric_value(p, value, &locale, &style, &settings)?;
            let formatted = apply_sign_display(formatted, &settings.sign_display);
            Ok(vm.allocate_string(formatted.into()))
        })
    }

    /// Reads the formatter's hidden slots that shape the digits, with their defaults.
    /// Reads the formatter's hidden slots that shape the digits, with their defaults.
    fn format_settings(&self, this: Value) -> FormatSettings {
        FormatSettings {
            minimum_fraction_digits: self
                .slot_number(this, NUMBER_FORMAT_MIN_FRACTION_SLOT)
                .unwrap_or_default() as usize,
            maximum_fraction_digits: self
                .slot_number(this, NUMBER_FORMAT_MAX_FRACTION_SLOT)
                .map(|digits| digits as usize),
            rounding_mode: self.slot_text(this, NUMBER_FORMAT_ROUNDING_MODE_SLOT, "halfExpand"),
            maximum_significant_digits: self
                .slot_number(this, NUMBER_FORMAT_MAX_SIGNIFICANT_SLOT)
                .map(|digits| digits as usize),
            minimum_significant_digits: self
                .slot_number(this, NUMBER_FORMAT_MIN_SIGNIFICANT_SLOT)
                .map(|digits| digits as usize),
            rounding_increment: self
                .slot_number(this, NUMBER_FORMAT_ROUNDING_INCREMENT_SLOT)
                .unwrap_or(1.0) as usize,
            notation: self.slot_text(this, NUMBER_FORMAT_NOTATION_SLOT, "standard"),
            compact_display: self.slot_text(this, NUMBER_FORMAT_COMPACT_DISPLAY_SLOT, "short"),
            numbering_system: self.slot_text(this, NUMBER_FORMAT_NUMBERING_SYSTEM_SLOT, "latn"),
            grouping_mode: self.slot_text(this, NUMBER_FORMAT_GROUPING_MODE_SLOT, "auto"),
            minimum_integer_digits: self
                .slot_number(this, NUMBER_FORMAT_MIN_INTEGER_SLOT)
                .unwrap_or(1.0) as usize,
            unit: self.hidden_string(this, NUMBER_FORMAT_UNIT_SLOT),
            unit_display: self.slot_text(this, NUMBER_FORMAT_UNIT_DISPLAY_SLOT, "short"),
            currency: self
                .hidden_string(this, NUMBER_FORMAT_CURRENCY_SLOT)
                .filter(|currency| !currency.is_empty()),
            currency_display: self.slot_text(this, NUMBER_FORMAT_CURRENCY_DISPLAY_SLOT, "symbol"),
            currency_sign: self.slot_text(this, NUMBER_FORMAT_CURRENCY_SIGN_SLOT, "standard"),
            rounding_priority: self.slot_text(this, NUMBER_FORMAT_ROUNDING_PRIORITY_SLOT, "auto"),
            sign_display: self.slot_text(this, NUMBER_FORMAT_SIGN_DISPLAY_SLOT, "auto"),
        }
    }

    /// The string a hidden slot holds, or `fallback` when the slot is missing.
    fn slot_text(&self, this: Value, slot: &str, fallback: &str) -> String {
        self.hidden_string(this, slot)
            .unwrap_or_else(|| fallback.into())
    }

    /// The number a hidden slot holds, if it holds one.
    fn slot_number(&self, this: Value, slot: &str) -> Option<f64> {
        self.hidden_value(this, slot).and_then(Value::as_number)
    }

    /// Formats the value the call passed: a BigInt, a decimal string on the direct path, or any
    /// other number.
    fn format_numeric_value(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        locale: &str,
        style: &str,
        settings: &FormatSettings,
    ) -> Result<String, JsError> {
        if let Some(Cell::BigInt(value)) = self.heap_reads().get(value) {
            return Ok(quench_intl::format_bigint(
                &value.to_string(),
                &quench_intl::BigIntFormatOptions {
                    locale,
                    style,
                    minimum_fraction_digits: settings.minimum_fraction_digits,
                    maximum_significant_digits: settings.maximum_significant_digits,
                },
            ));
        }
        if let Some(formatted) = self.format_decimal_fast_path(value, locale, style, settings) {
            return Ok(formatted);
        }
        let number = self.to_number(p, value)?;
        Ok(self.format_number_value(number, style, locale, settings))
    }

    /// A decimal string takes the direct path when no option changes its digits.
    fn format_decimal_fast_path(
        &self,
        value: Value,
        locale: &str,
        style: &str,
        settings: &FormatSettings,
    ) -> Option<String> {
        if style != "decimal"
            || settings.notation != "standard"
            || settings.minimum_significant_digits.is_some()
            || settings.maximum_significant_digits.is_some()
            || settings.rounding_increment != 1
        {
            return None;
        }
        let raw = self.heap_reads().string(value)?;
        format_decimal_string(
            raw.host_string(),
            locale,
            &settings.numbering_system,
            &settings.grouping_mode,
            settings.minimum_integer_digits,
            settings.minimum_fraction_digits,
            settings
                .maximum_fraction_digits
                .unwrap_or(DECIMAL_DEFAULT_FRACTION_DIGITS),
            &settings.rounding_mode,
        )
    }

    fn format_number_value(
        &self,
        value: f64,
        style: &str,
        locale: &str,
        settings: &FormatSettings,
    ) -> String {
        let number = if style == "percent" {
            value * PERCENT_SCALE
        } else {
            value
        };
        if let Some(text) = special_number_text(number, locale) {
            return text;
        }
        let notation = settings.notation.as_str();
        let negative = number.is_sign_negative();
        let absolute = number.abs();
        let compact_scale = if notation == "compact" {
            compact_scale(absolute, locale, &settings.compact_display)
        } else {
            0
        };
        let exponent = scientific_notation_exponent(notation, absolute);
        let scaled = scaled_magnitude(absolute, exponent, compact_scale);
        let plan = digit_plan(scaled, style, settings);
        let rounded = rounded_text(scaled, &plan, settings, negative);
        let (integer, fraction) = rounded.split_once('.').unwrap_or((&rounded, ""));
        let integer = format!(
            "{:0>width$}",
            integer,
            width = settings.minimum_integer_digits
        );
        let integer =
            group_integer_for_notation(integer, absolute, compact_scale, locale, settings);
        let text = signed_number_text(&integer, fraction, negative, locale);
        let text = notation_text(
            text,
            exponent,
            compact_scale,
            locale,
            &settings.compact_display,
        );
        let text = decorate_number_text(text, style, locale, settings);
        quench_intl::localize_digits(text, &settings.numbering_system)
    }
}
