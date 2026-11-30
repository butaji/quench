use super::*;

pub(crate) const HALF: f64 = 0.5;
const PARITY_MODULUS: i64 = 2;

#[derive(Clone, Copy)]
pub(super) enum DateRoundingMode {
    Ceil,
    Floor,
    Expand,
    HalfCeil,
    HalfFloor,
    HalfEven,
    HalfExpand,
    HalfTrunc,
    Trunc,
}

pub(super) fn parse_date_rounding_mode(value: &str) -> Option<DateRoundingMode> {
    match value {
        "ceil" => Some(DateRoundingMode::Ceil),
        "floor" => Some(DateRoundingMode::Floor),
        "expand" => Some(DateRoundingMode::Expand),
        "halfCeil" => Some(DateRoundingMode::HalfCeil),
        "halfFloor" => Some(DateRoundingMode::HalfFloor),
        "halfEven" => Some(DateRoundingMode::HalfEven),
        "halfExpand" => Some(DateRoundingMode::HalfExpand),
        "halfTrunc" => Some(DateRoundingMode::HalfTrunc),
        "trunc" => Some(DateRoundingMode::Trunc),
        _ => None,
    }
}

pub(super) fn is_trunc(mode: DateRoundingMode) -> bool {
    matches!(mode, DateRoundingMode::Trunc)
}

/// Maps negative zero to zero, leaving every other value as it is.
pub(super) fn without_negative_zero(value: f64) -> f64 {
    if value == 0.0 { 0.0 } else { value }
}

pub(super) fn round_date_difference(
    start: IsoDate,
    end: IsoDate,
    fields: &mut [f64; DURATION_RECORD_FIELDS],
    settings: &DateDifferenceOptions,
    date_sign: f64,
    duration_sign: f64,
) {
    if settings.smallest == DateUnit::Auto {
        return;
    }
    let scalar = match settings.smallest {
        DateUnit::Year => rounded_year_scalar(start, end, fields, date_sign, duration_sign),
        DateUnit::Month => rounded_month_scalar(start, end, fields, date_sign, duration_sign),
        DateUnit::Week => {
            fields[DURATION_WEEKS_FIELD] + fields[DURATION_DAYS_FIELD] / DAYS_PER_WEEK as f64
        }
        DateUnit::Day => fields[DURATION_DAYS_FIELD],
        DateUnit::Auto => return,
    };
    let rounded = without_negative_zero(round_date_scalar(
        scalar,
        settings.increment,
        settings.rounding_mode,
    ));
    set_rounded_fields(fields, settings, rounded);
    fields
        .iter_mut()
        .for_each(|field| *field = without_negative_zero(*field));
}

/// Stores a rounded value in its unit's field, zeroing the smaller units.
fn set_rounded_fields(
    fields: &mut [f64; DURATION_RECORD_FIELDS],
    settings: &DateDifferenceOptions,
    rounded: f64,
) {
    match settings.smallest {
        DateUnit::Year => {
            fields[DURATION_YEARS_FIELD] = rounded;
            fields[DURATION_MONTHS_FIELD] = 0.0;
            fields[DURATION_WEEKS_FIELD] = 0.0;
            fields[DURATION_DAYS_FIELD] = 0.0;
        }
        DateUnit::Month => {
            fields[DURATION_MONTHS_FIELD] = rounded;
            fields[DURATION_WEEKS_FIELD] = 0.0;
            fields[DURATION_DAYS_FIELD] = 0.0;
            if settings.largest == DateUnit::Year {
                let years = (rounded / MONTHS_PER_YEAR as f64).trunc();
                fields[DURATION_YEARS_FIELD] = years;
                fields[DURATION_MONTHS_FIELD] = rounded - years * MONTHS_PER_YEAR as f64;
            }
        }
        DateUnit::Week => {
            fields[DURATION_WEEKS_FIELD] = rounded;
            fields[DURATION_DAYS_FIELD] = 0.0;
        }
        DateUnit::Day | DateUnit::Auto => fields[DURATION_DAYS_FIELD] = rounded,
    }
}

fn rounded_year_scalar(
    start: IsoDate,
    end: IsoDate,
    fields: &[f64; DURATION_RECORD_FIELDS],
    date_sign: f64,
    duration_sign: f64,
) -> f64 {
    let years = fields[DURATION_YEARS_FIELD] * duration_sign;
    let Some(anchor) = temporal_date::shift_iso_months(
        start,
        (years * date_sign * MONTHS_PER_YEAR as f64) as i128,
    ) else {
        return fields[DURATION_YEARS_FIELD];
    };
    let remainder = (temporal_date::days_from_iso_date(end)
        - temporal_date::days_from_iso_date(anchor))
    .unsigned_abs() as f64;
    let year_step = if date_sign < 0.0 {
        -MONTHS_PER_YEAR
    } else {
        MONTHS_PER_YEAR
    };
    let Some(next_year) = temporal_date::shift_iso_months(anchor, year_step) else {
        return fields[DURATION_YEARS_FIELD];
    };
    let year_length = (temporal_date::days_from_iso_date(next_year)
        - temporal_date::days_from_iso_date(anchor))
    .unsigned_abs() as f64;
    (years + remainder / year_length) * duration_sign
}

fn rounded_month_scalar(
    start: IsoDate,
    end: IsoDate,
    fields: &[f64; DURATION_RECORD_FIELDS],
    date_sign: f64,
    duration_sign: f64,
) -> f64 {
    let months = fields[DURATION_MONTHS_FIELD] * duration_sign
        + fields[DURATION_YEARS_FIELD] * duration_sign * MONTHS_PER_YEAR as f64;
    let Some(anchor) = temporal_date::shift_iso_months(start, (months * date_sign) as i128) else {
        return fields[DURATION_MONTHS_FIELD];
    };
    let remainder = (temporal_date::days_from_iso_date(end)
        - temporal_date::days_from_iso_date(anchor))
    .unsigned_abs() as f64;
    let neighbor = temporal_date::shift_iso_months(anchor, if date_sign < 0.0 { -1 } else { 1 });
    let Some(neighbor) = neighbor else {
        return fields[DURATION_MONTHS_FIELD];
    };
    let month_length = (temporal_date::days_from_iso_date(neighbor)
        - temporal_date::days_from_iso_date(anchor))
    .unsigned_abs() as f64;
    (months + remainder / month_length) * duration_sign
}

pub(super) fn round_date_scalar(value: f64, increment: f64, mode: DateRoundingMode) -> f64 {
    let scaled = value / increment;
    let rounded = match mode {
        DateRoundingMode::Ceil => scaled.ceil(),
        DateRoundingMode::Floor => scaled.floor(),
        DateRoundingMode::Expand => round_away_from_zero(scaled),
        DateRoundingMode::HalfCeil => (scaled + HALF).floor(),
        DateRoundingMode::HalfFloor => (scaled - HALF).ceil(),
        DateRoundingMode::HalfEven => round_half_even(scaled),
        DateRoundingMode::HalfExpand => round_half_expand(scaled),
        DateRoundingMode::HalfTrunc => round_half_trunc(scaled),
        DateRoundingMode::Trunc => scaled.trunc(),
    };
    rounded * increment
}

fn round_away_from_zero(scaled: f64) -> f64 {
    if scaled.is_sign_negative() {
        scaled.floor()
    } else {
        scaled.ceil()
    }
}

fn round_half_even(scaled: f64) -> f64 {
    let floor = scaled.floor();
    let fraction = scaled - floor;
    if (fraction - HALF).abs() < f64::EPSILON {
        if (floor as i64) % PARITY_MODULUS == 0 {
            floor
        } else {
            floor + 1.0
        }
    } else if fraction < HALF {
        floor
    } else {
        floor + 1.0
    }
}

fn round_half_expand(scaled: f64) -> f64 {
    if scaled.is_sign_negative() {
        (scaled - HALF).ceil()
    } else {
        (scaled + HALF).floor()
    }
}

fn round_half_trunc(scaled: f64) -> f64 {
    let truncated = scaled.trunc();
    if scaled.abs() - truncated.abs() > HALF {
        truncated + scaled.signum()
    } else {
        truncated
    }
}
