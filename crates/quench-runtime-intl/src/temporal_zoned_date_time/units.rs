use super::*;
use crate::temporal_difference_options::DIFFERENCE_UNITS;

pub(super) fn normalize_zoned_difference_unit(value: &str) -> &str {
    value.strip_suffix('s').unwrap_or(value)
}

pub(super) fn canonical_zoned_difference_unit(value: &str) -> Option<&'static str> {
    let normalized = normalize_zoned_difference_unit(value);
    DIFFERENCE_UNITS
        .iter()
        .copied()
        .find(|unit| *unit == normalized)
}

pub(super) fn zoned_date_time_unit_rank(value: &str) -> usize {
    DIFFERENCE_UNITS
        .iter()
        .position(|unit| *unit == value)
        .unwrap_or(DIFFERENCE_UNITS.len())
}

pub(super) fn zoned_date_time_unit_nanoseconds(value: &str) -> Option<i128> {
    ZONED_DATE_TIME_ROUND_UNITS
        .iter()
        .find(|(unit, _, _)| *unit == value)
        .map(|(_, nanoseconds, _)| *nanoseconds)
}

pub(super) fn zoned_date_time_increment_is_valid(increment: i128, limit: i128) -> bool {
    increment >= MIN_ROUNDING_INCREMENT
        && if limit == MIN_ROUNDING_INCREMENT {
            increment == MIN_ROUNDING_INCREMENT
        } else {
            increment < limit && limit % increment == 0
        }
}
