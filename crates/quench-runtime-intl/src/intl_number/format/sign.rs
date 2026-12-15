//! The `signDisplay` option: which formatted numbers drop their sign or gain a plus.

use super::super::SignDisplay;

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
fn strips_sign(sign_display: SignDisplay, negative: bool, rounded_zero: bool) -> bool {
    match sign_display {
        SignDisplay::Never => true,
        SignDisplay::Negative => negative && rounded_zero,
        SignDisplay::ExceptZero => rounded_zero && negative,
        SignDisplay::Auto | SignDisplay::Always => false,
    }
}

/// Whether `signDisplay` adds a plus sign to a formatted number.
fn adds_plus(
    sign_display: SignDisplay,
    negative: bool,
    nan: bool,
    rounded_zero: bool,
    signed: bool,
) -> bool {
    match sign_display {
        SignDisplay::Always => !negative && !signed,
        SignDisplay::ExceptZero => !nan && !rounded_zero && !negative,
        SignDisplay::Auto | SignDisplay::Never | SignDisplay::Negative => false,
    }
}

/// The sign a formatted number shows under the `signDisplay` option.
pub(super) fn apply_sign_display(formatted: String, sign_display: SignDisplay) -> String {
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
