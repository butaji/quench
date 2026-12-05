use super::*;

pub(super) fn duration_total_time_out_of_range(values: &[f64]) -> bool {
    let total = values.iter().zip(DURATION_TIME_NANOSECOND_SCALES).try_fold(
        0_i128,
        |total, (value, scale)| {
            let value = *value as i128;
            total.checked_add(value.checked_mul(scale)?)
        },
    );
    total.is_none_or(|total| total.unsigned_abs() > DURATION_TOTAL_TIME_LIMIT_NANOS as u128)
}

const ROUNDING_HALF: f64 = 0.5;
const PARITY_DIVISOR: f64 = 2.0;

/// Turns negative zeros into positive zeros so that formatted results never print "-0".
pub(super) fn normalize_zero_fields(fields: &mut [f64; TEMPORAL_DURATION_FIELDS]) {
    fields.iter_mut().for_each(|value| {
        if *value == 0.0 {
            *value = 0.0;
        }
    });
}

pub(super) fn duration_clock_nanoseconds(fields: &[f64; TEMPORAL_DURATION_FIELDS]) -> i128 {
    fields[DURATION_HOURS_FIELD..]
        .iter()
        .zip(DURATION_TIME_NANOSECOND_SCALES[DURATION_HOURS_FIELD - DURATION_DAYS_FIELD..].iter())
        .map(|(value, scale)| *value as i128 * scale)
        .sum()
}

pub(super) fn balance_duration_time(
    left: &[f64; TEMPORAL_DURATION_FIELDS],
    right: &[f64; TEMPORAL_DURATION_FIELDS],
    subtract: bool,
) -> [f64; TEMPORAL_DURATION_FIELDS] {
    let direction = if subtract { -1_i128 } else { 1_i128 };
    let mut result = [0.0; TEMPORAL_DURATION_FIELDS];
    for (index, value) in result.iter_mut().enumerate().take(DURATION_DAYS_FIELD) {
        *value = left[index];
    }
    let days = left[DURATION_DAYS_FIELD] + direction as f64 * right[DURATION_DAYS_FIELD];
    let total = left[DURATION_HOURS_FIELD..]
        .iter()
        .zip(&right[DURATION_HOURS_FIELD..])
        .zip(
            DURATION_TIME_NANOSECOND_SCALES[DURATION_HOURS_FIELD - DURATION_DAYS_FIELD..]
                .iter()
                .copied(),
        )
        .map(|((left, right), scale)| (*left as i128 + direction * *right as i128) * scale)
        .sum::<i128>();
    let sign = total.signum();
    let mut remainder = total.unsigned_abs();
    let day_nanos = DURATION_TIME_NANOSECOND_SCALES[0] as u128;
    let largest = largest_balanced_unit(left, right, direction, days);
    if largest == DURATION_DAYS_FIELD {
        result[DURATION_DAYS_FIELD] = days + sign as f64 * (remainder / day_nanos) as f64;
        remainder %= day_nanos;
    } else {
        result[DURATION_DAYS_FIELD] = days;
    }
    for index in largest.max(DURATION_HOURS_FIELD)..TEMPORAL_DURATION_FIELDS {
        let scale = DURATION_TIME_NANOSECOND_SCALES[index - DURATION_DAYS_FIELD] as u128;
        result[index] = (remainder / scale) as f64 * sign as f64;
        remainder %= scale;
    }
    normalize_zero_fields(&mut result);
    result
}

/// The largest unit a balanced duration keeps: days when nonzero, else the first nonzero time field.
fn largest_balanced_unit(
    left: &[f64; TEMPORAL_DURATION_FIELDS],
    right: &[f64; TEMPORAL_DURATION_FIELDS],
    direction: i128,
    days: f64,
) -> usize {
    if days != 0.0 {
        DURATION_DAYS_FIELD
    } else {
        (DURATION_HOURS_FIELD..TEMPORAL_DURATION_FIELDS)
            .find(|index| left[*index] + direction as f64 * right[*index] != 0.0)
            .unwrap_or(DURATION_NANOSECONDS_FIELD)
    }
}

pub(super) fn divide_duration_nanos(nanos: i128, divisor: i128) -> f64 {
    let negative = nanos < 0;
    let absolute = nanos.unsigned_abs();
    let divisor = divisor as u128;
    let whole = absolute / divisor;
    let mut remainder = absolute % divisor;
    if remainder == 0 {
        return if negative {
            -(whole as f64)
        } else {
            whole as f64
        };
    }
    let mut decimal = format!("{whole}.");
    for _ in 0..DURATION_TOTAL_DECIMAL_DIGITS {
        if remainder == 0 {
            break;
        }
        remainder *= DECIMAL_RADIX as u128;
        decimal.push(char::from(b'0' + (remainder / divisor) as u8));
        remainder %= divisor;
    }
    let value = decimal.parse::<f64>().unwrap_or(f64::INFINITY);
    if negative { -value } else { value }
}

pub(super) fn parse_duration_unit(unit: &str) -> Option<usize> {
    let unit = unit.strip_suffix('s').unwrap_or(unit);
    DURATION_FIELDS
        .iter()
        .position(|field| field.strip_suffix('s').unwrap_or(field) == unit)
}

pub(super) fn round_duration_integer(value: i128, quantum: i128, mode: &str) -> i128 {
    let sign = value.signum();
    let absolute = value.unsigned_abs();
    let quantum = quantum as u128;
    let mut units = absolute / quantum;
    let remainder = absolute % quantum;
    let complement = quantum - remainder;
    if rounds_up_integer(mode, sign, remainder, complement, units) {
        units += 1;
    }
    units as i128 * sign
}

/// Whether the integer quotient rounds up; `complement` is the distance to the next multiple.
fn rounds_up_integer(
    mode: &str,
    sign: i128,
    remainder: u128,
    complement: u128,
    units: u128,
) -> bool {
    match mode {
        "ceil" => sign > 0 && remainder != 0,
        "floor" => sign < 0 && remainder != 0,
        "expand" => remainder != 0,
        "trunc" => false,
        _ => rounds_up_half(mode, sign, remainder, complement, units),
    }
}

fn rounds_up_half(mode: &str, sign: i128, remainder: u128, complement: u128, units: u128) -> bool {
    let tie_rounds_up = match mode {
        "halfCeil" => sign > 0,
        "halfFloor" => sign < 0,
        "halfTrunc" => false,
        "halfEven" => units & 1 == 1,
        _ => true,
    };
    remainder > complement || remainder == complement && tie_rounds_up
}

pub(super) fn duration_round_unit_nanoseconds(unit: usize) -> i128 {
    match unit {
        DURATION_WEEKS_FIELD => DURATION_TIME_NANOSECOND_SCALES[0] * DURATION_DAYS_PER_WEEK,
        DURATION_DAYS_FIELD..=DURATION_NANOSECONDS_FIELD => {
            DURATION_TIME_NANOSECOND_SCALES[unit - DURATION_DAYS_FIELD]
        }
        _ => 0,
    }
}

pub(super) fn balance_duration_time_units(
    nanoseconds: i128,
    largest: usize,
    fields: &mut [f64; TEMPORAL_DURATION_FIELDS],
) {
    let sign = nanoseconds.signum();
    let mut remainder = nanoseconds.unsigned_abs();
    for unit in largest.max(DURATION_HOURS_FIELD)..=DURATION_NANOSECONDS_FIELD {
        let scale = DURATION_TIME_NANOSECOND_SCALES[unit - DURATION_DAYS_FIELD] as u128;
        fields[unit] = (remainder / scale) as f64 * sign as f64;
        remainder %= scale;
    }
}

pub(super) fn balance_duration_time_units_into(
    nanoseconds: i128,
    fields: &mut [f64; TEMPORAL_DURATION_FIELDS],
) {
    let sign = nanoseconds.signum();
    let mut remainder = nanoseconds.unsigned_abs();
    for unit in DURATION_HOURS_FIELD..=DURATION_NANOSECONDS_FIELD {
        let scale = DURATION_TIME_NANOSECOND_SCALES[unit - DURATION_DAYS_FIELD] as u128;
        fields[unit] += (remainder / scale) as f64 * sign as f64;
        remainder %= scale;
    }
}

pub(super) fn round_duration_number(value: f64, mode: &str) -> f64 {
    let truncated = value.trunc();
    let remainder = value - truncated;
    let increment = rounds_up_number(mode, value, truncated, remainder);
    if increment {
        truncated + value.signum()
    } else {
        truncated
    }
}

fn rounds_up_number(mode: &str, value: f64, truncated: f64, remainder: f64) -> bool {
    let absolute_remainder = remainder.abs();
    match mode {
        "ceil" => remainder > 0.0,
        "floor" => remainder < 0.0,
        "expand" => remainder != 0.0,
        "trunc" => false,
        _ => {
            absolute_remainder > ROUNDING_HALF
                || absolute_remainder == ROUNDING_HALF && half_tie_rounds_up(mode, value, truncated)
        }
    }
}

fn half_tie_rounds_up(mode: &str, value: f64, truncated: f64) -> bool {
    match mode {
        "halfCeil" => value > 0.0,
        "halfFloor" => value < 0.0,
        "halfTrunc" => false,
        "halfEven" => truncated % PARITY_DIVISOR != 0.0,
        _ => true,
    }
}
