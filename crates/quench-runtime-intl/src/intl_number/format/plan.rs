use super::*;

/// How a number's digits are rounded: where it is rounded to, and how many fraction digits
/// (or significant digits) it keeps at least.
pub(super) struct DigitPlan {
    use_significant: bool,
    precision: i32,
    minimum: usize,
    increment: usize,
    significant_maximum: Option<usize>,
}

/// The text a non-finite or NaN number formats to, if it is one.
pub(super) fn special_number_text(number: f64, locale: &str) -> Option<String> {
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
fn fraction_maximum(scaled: f64, style: NumberStyle, settings: &FormatSettings) -> usize {
    settings.digits.maximum_fraction_digits.unwrap_or_else(|| {
        if settings.presentation.notation == Notation::Compact && settings.digits.maximum_significant_digits.is_none() {
            compact_fraction_digits(scaled)
        } else if style == NumberStyle::Currency {
            CURRENCY_DEFAULT_FRACTION_DIGITS
        } else if style == NumberStyle::Percent {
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
    let minimum_digits = settings.digits.minimum_significant_digits.unwrap_or(1);
    let minimum = if scaled == 0.0 {
        minimum_digits.saturating_sub(1)
    } else {
        (minimum_digits as i32 - magnitude).clamp(0, FRACTION_DIGIT_CLAMP) as usize
    };
    (maximum, minimum)
}

/// The digit bounds of a scaled number under the formatter's significant and fraction settings.
pub(super) fn digit_plan(scaled: f64, style: NumberStyle, settings: &FormatSettings) -> DigitPlan {
    let fraction_maximum = fraction_maximum(scaled, style, settings);
    let significant_maximum = settings.digits.maximum_significant_digits.or_else(|| {
        settings
            .digits
            .minimum_significant_digits
            .map(|_| NUMBER_FORMAT_MAX_SIGNIFICANT_DIGITS as usize)
    });
    let significant =
        significant_maximum.map(|digits| significant_fractions(scaled, settings, digits));
    let use_significant = match (settings.digits.rounding_priority, significant) {
        (_, None) => false,
        (RoundingPriority::Auto, Some(_)) => true,
        (RoundingPriority::MorePrecision, Some((significant, _))) => {
            significant > fraction_maximum as i32
        }
        (RoundingPriority::LessPrecision, Some((significant, _))) => {
            significant < fraction_maximum as i32
        }
    };
    let (precision, minimum, increment) = match significant {
        Some((maximum, minimum)) if use_significant => (maximum, minimum, 1),
        _ => (
            fraction_maximum as i32,
            settings.digits.minimum_fraction_digits,
            settings.digits.rounding_increment,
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

/// The scaled number rounded to its digit plan, with its fraction padded or trimmed.
pub(super) fn rounded_text(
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
            settings.digits.rounding_mode,
            negative,
        )
    } else {
        let rounded = round_number_at_precision(
            scaled,
            plan.precision,
            plan.increment,
            settings.digits.rounding_mode,
            negative,
        );
        format!("{rounded:.maximum$}")
    };
    fit_fraction_digits(text, plan.minimum)
}
