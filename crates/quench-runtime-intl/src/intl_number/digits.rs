/// The base of the powers that scale a number to its notation or its rounding unit.
pub(crate) const DECIMAL_BASE: f64 = 10.0;
/// The most fraction digits a rounding scale reaches.
const FRACTION_DIGIT_LIMIT: usize = 100;
/// The digits between two group separators of an integer.
const DIGITS_PER_GROUP: usize = 3;
/// The fewest digits a `min2` grouping separates.
const MIN2_GROUPING_DIGITS: usize = 5;
/// The exponent step of engineering notation.
const ENGINEERING_EXPONENT_STEP: i32 = 3;
use quench_runtime::units::HALF_DIGIT;
use quench_temporal::RoundingMode;
/// The divisor that tells an even digit from an odd one.
const PARITY_DIVISOR: u8 = 2;
/// The fraction a rounding decision treats as a tie.
use crate::temporal_date_difference::rounding::HALF;
/// How far a scaled value may sit from a tie and still count as one.
const TIE_TOLERANCE: f64 = 1e-9;
/// The digits an en-IN integer keeps in its last group.
const INDIAN_TAIL_DIGITS: usize = 3;
/// The digits of each en-IN group before the last.
const INDIAN_GROUP_DIGITS: usize = 2;

pub(crate) fn group_decimal_integer(value: &str) -> String {
    let mut output = String::with_capacity(value.len() + value.len() / DIGITS_PER_GROUP);
    for (index, character) in value.chars().enumerate() {
        if index > 0 && (value.len() - index).is_multiple_of(DIGITS_PER_GROUP) {
            output.push(',');
        }
        output.push(character);
    }
    output
}

/// Whether an integer's digits are grouped under the `useGrouping` mode.
pub(crate) fn should_group_integer(value: &str, mode: &str) -> bool {
    if mode == "false" {
        return false;
    }
    let digit_count = value.trim_start_matches('0').len().max(1);
    match mode {
        "min2" => digit_count >= MIN2_GROUPING_DIGITS,
        _ => digit_count > DIGITS_PER_GROUP,
    }
}

pub(crate) fn scientific_exponent(value: f64, engineering: bool) -> i32 {
    if value == 0.0 || !value.is_finite() {
        return 0;
    }
    let mut exponent = value.log10().floor() as i32;
    if engineering {
        exponent -= exponent.rem_euclid(ENGINEERING_EXPONENT_STEP);
    }
    exponent
}

pub(crate) fn compact_fraction_digits(value: f64) -> usize {
    if value == 0.0 || !value.is_finite() {
        return 0;
    }
    (1 - value.abs().log10().floor() as i32).max(0) as usize
}

/// The significant digits of a value, without leading zeroes, and the position of its decimal
/// point among them.
fn significant_digits(value: f64) -> (Vec<char>, i32) {
    let text = value.to_string();
    let (mantissa, exponent) = text
        .split_once(['e', 'E'])
        .map_or((text.as_str(), 0), |(mantissa, exponent)| {
            (mantissa, exponent.parse::<i32>().unwrap_or_default())
        });
    let decimal_position = mantissa.find('.').unwrap_or(mantissa.len()) as i32 + exponent;
    let mut digits = mantissa
        .chars()
        .filter(char::is_ascii_digit)
        .collect::<Vec<_>>();
    let leading_zeroes = digits.iter().take_while(|digit| **digit == '0').count();
    digits.drain(..leading_zeroes);
    (digits, decimal_position - leading_zeroes as i32)
}

/// The digits a rounding decision looks at: the first discarded digit, whether any later one is
/// nonzero, whether any discarded digit is nonzero, and whether the last kept digit is odd.
struct Discard {
    first: u8,
    tail_nonzero: bool,
    any_nonzero: bool,
    retained_odd: bool,
}

/// The rounding modes that decide by the discarded digits alone, or `None` for a half mode.
fn directed_round_up(mode: RoundingMode, negative: bool, any_nonzero: bool) -> Option<bool> {
    match mode {
        RoundingMode::Ceil => Some(!negative && any_nonzero),
        RoundingMode::Floor => Some(negative && any_nonzero),
        RoundingMode::Expand => Some(any_nonzero),
        RoundingMode::Trunc => Some(false),
        RoundingMode::HalfCeil
        | RoundingMode::HalfFloor
        | RoundingMode::HalfExpand
        | RoundingMode::HalfTrunc
        | RoundingMode::HalfEven => None,
    }
}

/// The half modes round up past a half digit, and a tie is decided by the mode.
fn half_round_up(mode: RoundingMode, negative: bool, discard: &Discard) -> bool {
    let tie_break = match mode {
        RoundingMode::HalfTrunc => false,
        RoundingMode::HalfFloor => negative,
        RoundingMode::HalfCeil => !negative,
        RoundingMode::HalfEven => discard.retained_odd,
        RoundingMode::HalfExpand
        | RoundingMode::Ceil
        | RoundingMode::Floor
        | RoundingMode::Expand
        | RoundingMode::Trunc => return discard.first >= HALF_DIGIT,
    };
    discard.first > HALF_DIGIT || discard.first == HALF_DIGIT && (discard.tail_nonzero || tie_break)
}

fn digit_round_up(mode: RoundingMode, negative: bool, discard: &Discard) -> bool {
    match directed_round_up(mode, negative, discard.any_nonzero) {
        Some(round_up) => round_up,
        None => half_round_up(mode, negative, discard),
    }
}

/// Whether the digits past the `maximum` kept ones round the kept run up.
fn significant_round_up(mode: RoundingMode, digits: &[char], maximum: usize, negative: bool) -> bool {
    let discarded = &digits[maximum..];
    let discard = Discard {
        first: discarded.first().copied().unwrap_or('0') as u8 - b'0',
        tail_nonzero: discarded.iter().skip(1).any(|digit| *digit != '0'),
        any_nonzero: discarded.iter().any(|digit| *digit != '0'),
        retained_odd: (digits[maximum.saturating_sub(1)] as u8 - b'0') % PARITY_DIVISOR == 1,
    };
    digit_round_up(mode, negative, &discard)
}

/// Adds one to a run of decimal digits, carrying through the nines.
fn increment_digit_run_chars(digits: &mut Vec<char>) {
    for digit in digits.iter_mut().rev() {
        if *digit != '9' {
            *digit = ((*digit as u8) + 1) as char;
            break;
        }
        *digit = '0';
    }
    if digits.iter().all(|digit| *digit == '0') {
        digits.insert(0, '1');
    }
}

pub(crate) fn format_significant_integer(
    value: f64,
    maximum: usize,
    mode: RoundingMode,
    negative: bool,
) -> String {
    let (mut digits, decimal_position) = significant_digits(value);
    if digits.len() > maximum {
        let round_up = significant_round_up(mode, &digits, maximum, negative);
        digits.truncate(maximum);
        if round_up {
            increment_digit_run_chars(&mut digits);
        }
    }
    let target_length = (decimal_position.max(0) as usize).max(digits.len());
    digits.resize(target_length, '0');
    digits.into_iter().collect()
}

pub(crate) fn group_decimal_integer_locale(value: &str, locale: &str) -> String {
    if locale.starts_with("en-IN") {
        return group_indian_integer(value);
    }
    let grouped = group_decimal_integer(value);
    if locale.starts_with("de") {
        grouped.replace(',', ".")
    } else if locale.starts_with("pt") {
        grouped.replace(',', "\u{a0}")
    } else {
        grouped
    }
}

/// Groups an integer the en-IN way: a last group of three, then groups of two.
fn group_indian_integer(value: &str) -> String {
    let mut digits = value.chars().rev();
    let tail = digits.by_ref().take(INDIAN_TAIL_DIGITS).collect::<String>();
    let rest = digits.collect::<Vec<_>>();
    let mut groups = Vec::new();
    for pair in rest.chunks(INDIAN_GROUP_DIGITS) {
        groups.push(
            pair.iter()
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>(),
        );
    }
    groups
        .into_iter()
        .rev()
        .chain(std::iter::once(tail.chars().rev().collect()))
        .collect::<Vec<String>>()
        .join(",")
}

/// The sign of a decimal string and the digits after it.
fn split_decimal_sign(value: &str) -> (bool, &str) {
    match value.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, value.strip_prefix('+').unwrap_or(value)),
    }
}

/// The integer and fraction parts of an unsigned decimal string of digits, if it is one.
fn split_decimal_digits(unsigned: &str) -> Option<(&str, &str)> {
    if unsigned.is_empty()
        || !unsigned
            .chars()
            .all(|character| character.is_ascii_digit() || character == '.')
    {
        return None;
    }
    let (integer, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    if integer.is_empty() || fraction.contains('.') {
        return None;
    }
    Some((integer, fraction))
}

/// Whether a decimal string's discarded digits round the kept fraction up under `mode`.
fn decimal_round_up(
    mode: RoundingMode,
    discarded: &[u8],
    first: u8,
    tail_nonzero: bool,
    retained_last: u8,
    negative: bool,
) -> bool {
    let discard = Discard {
        first,
        tail_nonzero,
        any_nonzero: discarded.iter().any(|digit| *digit != b'0'),
        retained_odd: retained_last % PARITY_DIVISOR == 1,
    };
    digit_round_up(mode, negative, &discard)
}

/// Rounds a decimal string's fraction to `maximum` digits, carrying into the integer when the
/// rounding goes up.
fn round_decimal_fraction(
    integer: String,
    fraction: String,
    maximum: usize,
    rounding_mode: RoundingMode,
    negative: bool,
) -> Option<(String, String)> {
    let discarded = &fraction.as_bytes()[maximum..];
    let first = discarded[0] - b'0';
    let tail_nonzero = discarded[1..].iter().any(|digit| *digit != b'0');
    let retained_last = if maximum == 0 {
        integer.as_bytes().last().copied().unwrap_or(b'0') - b'0'
    } else {
        fraction.as_bytes()[maximum - 1] - b'0'
    };
    let round_up = decimal_round_up(
        rounding_mode,
        discarded,
        first,
        tail_nonzero,
        retained_last,
        negative,
    );
    let mut fraction = fraction;
    fraction.truncate(maximum);
    if !round_up {
        return Some((integer, fraction));
    }
    let mut digits = format!("{integer}{fraction}").into_bytes();
    increment_decimal_digits(&mut digits);
    let digits = String::from_utf8(digits).ok()?;
    let split = digits.len().saturating_sub(maximum);
    Some((digits[..split].to_owned(), digits[split..].to_owned()))
}

/// Pads a fraction with zeroes to `minimum` digits and drops the trailing zeroes above it.
fn fit_decimal_fraction(fraction: &mut String, minimum: usize) {
    while fraction.ends_with('0') && fraction.len() > minimum {
        fraction.pop();
    }
    while fraction.len() < minimum {
        fraction.push('0');
    }
}

pub(crate) fn format_decimal_string(
    value: &str,
    locale: &str,
    numbering_system: &str,
    grouping_mode: &str,
    minimum_integer_digits: usize,
    minimum_fraction_digits: usize,
    maximum_fraction_digits: usize,
    rounding_mode: RoundingMode,
) -> Option<String> {
    let (negative, unsigned) = split_decimal_sign(value);
    let (integer, fraction) = split_decimal_digits(unsigned)?;
    let mut integer = integer.to_owned();
    let mut fraction = fraction.to_owned();
    if fraction.len() > maximum_fraction_digits {
        (integer, fraction) = round_decimal_fraction(
            integer,
            fraction,
            maximum_fraction_digits,
            rounding_mode,
            negative,
        )?;
    }
    fit_decimal_fraction(&mut fraction, minimum_fraction_digits);
    if integer.len() < minimum_integer_digits {
        integer = format!(
            "{}{}",
            "0".repeat(minimum_integer_digits - integer.len()),
            integer
        );
    }
    Some(decimal_text(
        negative,
        integer,
        &fraction,
        locale,
        grouping_mode,
        numbering_system,
    ))
}

/// The text of a decimal number from its digits: grouped integer, locale separator, sign.
fn decimal_text(
    negative: bool,
    mut integer: String,
    fraction: &str,
    locale: &str,
    grouping_mode: &str,
    numbering_system: &str,
) -> String {
    if should_group_integer(&integer, grouping_mode) {
        integer = group_decimal_integer_locale(&integer, locale);
    }
    let decimal = if uses_comma_decimal(locale) { "," } else { "." };
    let sign = if negative { "-" } else { "" };
    let text = if fraction.is_empty() {
        format!("{sign}{integer}")
    } else {
        format!("{sign}{integer}{decimal}{fraction}")
    };
    quench_intl::localize_digits(text, numbering_system)
}

pub(crate) fn increment_decimal_digits(digits: &mut Vec<u8>) {
    for digit in digits.iter_mut().rev() {
        if *digit < b'9' {
            *digit += 1;
            return;
        }
        *digit = b'0';
    }
    digits.insert(0, b'1');
}

/// Whether a locale writes its decimal separator as a comma, unless a Unicode extension in the
/// locale names its own separators.
pub(crate) fn uses_comma_decimal(locale: &str) -> bool {
    !locale.contains("-u-") && (locale.starts_with("de") || locale.starts_with("pt"))
}

/// The number of digits a scaled value rounds to `scale`; the rounding unit is `increment`.
pub(crate) fn round_number(
    value: f64,
    fraction_digits: usize,
    increment: usize,
    mode: RoundingMode,
    negative: bool,
) -> f64 {
    let scale = DECIMAL_BASE.powi(fraction_digits.min(FRACTION_DIGIT_LIMIT) as i32);
    let increment = increment as f64;
    let scaled = value * scale / increment;
    let magnitude_rounded = match round_directed(scaled, mode, negative) {
        Some(rounded) => rounded,
        None => round_half(scaled, mode, negative),
    };
    magnitude_rounded * increment / scale
}

/// The rounding modes that do not look at the fraction's position against a half.
fn round_directed(scaled: f64, mode: RoundingMode, negative: bool) -> Option<f64> {
    match mode {
        RoundingMode::Ceil if negative => Some(scaled.floor()),
        RoundingMode::Ceil => Some(scaled.ceil()),
        RoundingMode::Floor if negative => Some(scaled.ceil()),
        RoundingMode::Floor => Some(scaled.floor()),
        RoundingMode::Expand => Some(scaled.ceil()),
        RoundingMode::Trunc => Some(scaled.floor()),
        RoundingMode::HalfCeil
        | RoundingMode::HalfFloor
        | RoundingMode::HalfExpand
        | RoundingMode::HalfTrunc
        | RoundingMode::HalfEven => None,
    }
}

/// The rounding modes that round a value to its nearer neighbour, with ties decided by the mode.
fn round_half(scaled: f64, mode: RoundingMode, negative: bool) -> f64 {
    let lower = scaled.floor();
    let fraction = scaled - lower;
    let tie = (fraction - HALF).abs() <= TIE_TOLERANCE;
    if !tie {
        return if fraction < HALF { lower } else { lower + 1.0 };
    }
    let keeps_lower = match mode {
        RoundingMode::HalfTrunc => true,
        RoundingMode::HalfFloor => !negative,
        RoundingMode::HalfCeil => negative,
        RoundingMode::HalfEven => (lower as i64) % (PARITY_DIVISOR as i64) == 0,
        RoundingMode::HalfExpand
        | RoundingMode::Ceil
        | RoundingMode::Floor
        | RoundingMode::Expand
        | RoundingMode::Trunc => false,
    };
    if keeps_lower { lower } else { lower + 1.0 }
}

pub(crate) fn round_number_at_precision(
    value: f64,
    fraction_digits: i32,
    increment: usize,
    mode: RoundingMode,
    negative: bool,
) -> f64 {
    if fraction_digits >= 0 {
        return round_number(value, fraction_digits as usize, increment, mode, negative);
    }
    let quantum = DECIMAL_BASE.powi(-fraction_digits);
    round_number(value / quantum, 0, 1, mode, negative) * quantum
}
