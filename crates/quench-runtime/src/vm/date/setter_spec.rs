//! The `Date.prototype` setters: which component each writes and how its arguments are taken.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct DateSetter {
    pub(super) utc: bool,
    pub(super) start_component: usize,
    pub(super) required_arguments: usize,
    pub(super) maximum_arguments: usize,
    pub(super) recovers_invalid_date: bool,
    pub(super) legacy_year: bool,
}

const fn spec(
    utc: bool,
    start_component: usize,
    maximum_arguments: usize,
    recovers_invalid_date: bool,
    legacy_year: bool,
) -> DateSetter {
    DateSetter {
        utc,
        start_component,
        required_arguments: REQUIRED_DATE_SETTER_ARGUMENTS,
        maximum_arguments,
        recovers_invalid_date,
        legacy_year,
    }
}

const DATE_SETTERS: &[(Native, DateSetter)] = &[
    (
        Native::DateSetFullYear,
        spec(
            false,
            YEAR_COMPONENT,
            DATE_SETTER_YEAR_ARGUMENT_LIMIT,
            true,
            false,
        ),
    ),
    (
        Native::DateSetUTCFullYear,
        spec(
            true,
            YEAR_COMPONENT,
            DATE_SETTER_YEAR_ARGUMENT_LIMIT,
            true,
            false,
        ),
    ),
    (
        Native::DateSetYear,
        spec(
            false,
            YEAR_COMPONENT,
            DATE_SETTER_DAY_ARGUMENT_LIMIT,
            true,
            true,
        ),
    ),
    (
        Native::DateSetMonth,
        spec(
            false,
            MONTH_COMPONENT,
            DATE_SETTER_MONTH_ARGUMENT_LIMIT,
            false,
            false,
        ),
    ),
    (
        Native::DateSetUTCMonth,
        spec(
            true,
            MONTH_COMPONENT,
            DATE_SETTER_MONTH_ARGUMENT_LIMIT,
            false,
            false,
        ),
    ),
    (
        Native::DateSetDate,
        spec(
            false,
            DAY_COMPONENT,
            DATE_SETTER_DAY_ARGUMENT_LIMIT,
            false,
            false,
        ),
    ),
    (
        Native::DateSetUTCDate,
        spec(
            true,
            DAY_COMPONENT,
            DATE_SETTER_DAY_ARGUMENT_LIMIT,
            false,
            false,
        ),
    ),
    (
        Native::DateSetHours,
        spec(
            false,
            HOUR_COMPONENT,
            DATE_SETTER_HOUR_ARGUMENT_LIMIT,
            false,
            false,
        ),
    ),
    (
        Native::DateSetUTCHours,
        spec(
            true,
            HOUR_COMPONENT,
            DATE_SETTER_HOUR_ARGUMENT_LIMIT,
            false,
            false,
        ),
    ),
    (
        Native::DateSetMinutes,
        spec(
            false,
            MINUTE_COMPONENT,
            DATE_SETTER_MINUTE_ARGUMENT_LIMIT,
            false,
            false,
        ),
    ),
    (
        Native::DateSetUTCMinutes,
        spec(
            true,
            MINUTE_COMPONENT,
            DATE_SETTER_MINUTE_ARGUMENT_LIMIT,
            false,
            false,
        ),
    ),
    (
        Native::DateSetSeconds,
        spec(
            false,
            SECOND_COMPONENT,
            DATE_SETTER_SECOND_ARGUMENT_LIMIT,
            false,
            false,
        ),
    ),
    (
        Native::DateSetUTCSeconds,
        spec(
            true,
            SECOND_COMPONENT,
            DATE_SETTER_SECOND_ARGUMENT_LIMIT,
            false,
            false,
        ),
    ),
    (
        Native::DateSetMilliseconds,
        spec(
            false,
            MILLISECOND_COMPONENT,
            DATE_SETTER_MILLISECOND_ARGUMENT_LIMIT,
            false,
            false,
        ),
    ),
    (
        Native::DateSetUTCMilliseconds,
        spec(
            true,
            MILLISECOND_COMPONENT,
            DATE_SETTER_MILLISECOND_ARGUMENT_LIMIT,
            false,
            false,
        ),
    ),
];

impl DateSetter {
    pub(super) fn from_native(native: Native) -> Option<Self> {
        DATE_SETTERS
            .iter()
            .find(|(candidate, _)| *candidate == native)
            .map(|&(_, setter)| setter)
    }
}
