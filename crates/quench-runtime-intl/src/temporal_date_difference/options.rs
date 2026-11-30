use super::*;

const DATE_DIFFERENCE_ROUNDING_INCREMENT_LIMIT: f64 = 1_000_000_000.0;
const DATE_MONTH_ROUNDING_INCREMENT_LIMIT: f64 = 100_000_000.0;
const WEEK_UNIT_RANK: u8 = 2;
const DAY_UNIT_RANK: u8 = 3;

pub(super) struct DateDifferenceOptions {
    pub(super) largest: DateUnit,
    pub(super) smallest: DateUnit,
    pub(super) increment: f64,
    pub(super) rounding_mode: DateRoundingMode,
}

pub(super) enum ParsedOption<T> {
    Missing,
    Valid(T),
    Invalid,
}

impl<T> ParsedOption<T> {
    /// The option's value, `default` when missing, `None` when invalid.
    fn resolve(self, default: T) -> Option<T> {
        match self {
            Self::Missing => Some(default),
            Self::Valid(value) => Some(value),
            Self::Invalid => None,
        }
    }
}

impl DateDifferenceOptions {
    /// A plain date difference's defaults: whole days, truncated.
    pub(super) const DATE: Self = Self {
        largest: DateUnit::Day,
        smallest: DateUnit::Auto,
        increment: 1.0,
        rounding_mode: DateRoundingMode::Trunc,
    };
    /// A year-month difference's defaults: years and months, truncated to the month.
    pub(super) const YEAR_MONTH: Self = Self {
        largest: DateUnit::Year,
        smallest: DateUnit::Month,
        increment: 1.0,
        rounding_mode: DateRoundingMode::Trunc,
    };
}

pub(super) fn year_month_difference_settings(
    vm: &mut Vm,
    p: &ResidualProgram,
    largest: ParsedOption<DateUnit>,
    smallest: ParsedOption<DateUnit>,
    increment: f64,
    rounding_mode: ParsedOption<DateRoundingMode>,
) -> Result<DateDifferenceOptions, JsError> {
    let largest = match largest {
        ParsedOption::Missing | ParsedOption::Valid(DateUnit::Auto) => DateUnit::Year,
        ParsedOption::Valid(unit @ (DateUnit::Year | DateUnit::Month)) => unit,
        ParsedOption::Valid(_) | ParsedOption::Invalid => {
            return Err(vm.range_error(p, "Invalid largestUnit".into()));
        }
    };
    let smallest = match smallest {
        ParsedOption::Missing | ParsedOption::Valid(DateUnit::Auto) => DateUnit::Month,
        ParsedOption::Valid(unit @ (DateUnit::Year | DateUnit::Month)) => unit,
        ParsedOption::Valid(_) | ParsedOption::Invalid => {
            return Err(vm.range_error(p, "Invalid smallestUnit".into()));
        }
    };
    let rounding_mode = rounding_mode
        .resolve(DateRoundingMode::Trunc)
        .ok_or_else(|| vm.range_error(p, "Invalid roundingMode".into()))?;
    if !increment.is_finite()
        || !(1.0..=DATE_DIFFERENCE_ROUNDING_INCREMENT_LIMIT).contains(&increment)
        || !valid_date_unit_order(largest, smallest)
    {
        return Err(vm.range_error(p, "Invalid difference options".into()));
    }
    Ok(DateDifferenceOptions {
        largest,
        smallest,
        increment,
        rounding_mode,
    })
}

pub(super) fn validate_date_difference_options(
    vm: &mut Vm,
    p: &ResidualProgram,
    largest: ParsedOption<DateUnit>,
    smallest: ParsedOption<DateUnit>,
    increment: f64,
    rounding_mode: ParsedOption<DateRoundingMode>,
) -> Result<DateDifferenceOptions, JsError> {
    let largest = largest
        .resolve(DateUnit::Auto)
        .ok_or_else(|| vm.range_error(p, "Invalid largestUnit".into()))?;
    let smallest = smallest
        .resolve(DateUnit::Auto)
        .ok_or_else(|| vm.range_error(p, "Invalid smallestUnit".into()))?;
    let rounding_mode = rounding_mode
        .resolve(DateRoundingMode::Trunc)
        .ok_or_else(|| vm.range_error(p, "Invalid roundingMode".into()))?;
    if !increment.is_finite()
        || !(1.0..=DATE_DIFFERENCE_ROUNDING_INCREMENT_LIMIT).contains(&increment)
    {
        return Err(vm.range_error(p, "Invalid roundingIncrement".into()));
    }
    if !valid_date_unit_order(largest, smallest) {
        return Err(vm.range_error(p, "smallestUnit is larger than largestUnit".into()));
    }
    let smallest = date_difference_smallest_unit(smallest, increment, rounding_mode);
    let largest = date_difference_largest_unit(largest, smallest);
    if smallest == DateUnit::Month && increment >= DATE_MONTH_ROUNDING_INCREMENT_LIMIT {
        return Err(vm.range_error(p, "Rounded PlainDate is out of range".into()));
    }
    Ok(DateDifferenceOptions {
        largest,
        smallest,
        increment,
        rounding_mode,
    })
}

/// A non-default increment or rounding mode with no smallest unit rounds to whole days.
fn date_difference_smallest_unit(
    smallest: DateUnit,
    increment: f64,
    rounding_mode: DateRoundingMode,
) -> DateUnit {
    if smallest == DateUnit::Auto && (increment != 1.0 || !is_trunc(rounding_mode)) {
        DateUnit::Day
    } else {
        smallest
    }
}

/// An automatic largest unit is the smallest unit, or days when both are automatic.
fn date_difference_largest_unit(largest: DateUnit, smallest: DateUnit) -> DateUnit {
    match (largest, smallest) {
        (DateUnit::Auto, DateUnit::Auto) => DateUnit::Day,
        (DateUnit::Auto, _) => smallest,
        _ => largest,
    }
}

pub(super) fn parse_date_unit(value: &str) -> Option<DateUnit> {
    match value {
        "auto" => Some(DateUnit::Auto),
        "year" | "years" => Some(DateUnit::Year),
        "month" | "months" => Some(DateUnit::Month),
        "week" | "weeks" => Some(DateUnit::Week),
        "day" | "days" => Some(DateUnit::Day),
        _ => None,
    }
}

fn valid_date_unit_order(largest: DateUnit, smallest: DateUnit) -> bool {
    if largest == DateUnit::Auto || smallest == DateUnit::Auto {
        return true;
    }
    date_unit_rank(smallest) >= date_unit_rank(largest)
}

fn date_unit_rank(unit: DateUnit) -> u8 {
    match unit {
        DateUnit::Year => 0,
        DateUnit::Month => 1,
        DateUnit::Week => WEEK_UNIT_RANK,
        DateUnit::Day => DAY_UNIT_RANK,
        DateUnit::Auto => 0,
    }
}
