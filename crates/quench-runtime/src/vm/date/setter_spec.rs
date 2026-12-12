//! The `Date.prototype` setters: which component each writes and how its arguments are taken.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct DateSetter {
    pub(super) utc: bool,
    pub(super) start_component: usize,
    pub(super) maximum_arguments: usize,
    pub(super) recovers_invalid_date: bool,
    pub(super) legacy_year: bool,
}

/// The setters of one starting component: the local one, its UTC twin where it has one, and how
/// both take their arguments.
struct SetterRow {
    local: Native,
    utc: Option<Native>,
    start_component: usize,
    maximum_arguments: usize,
    recovers_invalid_date: bool,
    legacy_year: bool,
}

const fn row(local: Native, utc: Native, start_component: usize, maximum_arguments: usize) -> SetterRow {
    SetterRow {
        local,
        utc: Some(utc),
        start_component,
        maximum_arguments,
        recovers_invalid_date: false,
        legacy_year: false,
    }
}

const DATE_SETTERS: &[SetterRow] = &[
    SetterRow {
        recovers_invalid_date: true,
        ..row(
            Native::DateSetFullYear,
            Native::DateSetUTCFullYear,
            YEAR_COMPONENT,
            DATE_SETTER_YEAR_ARGUMENT_LIMIT,
        )
    },
    SetterRow {
        local: Native::DateSetYear,
        utc: None,
        start_component: YEAR_COMPONENT,
        maximum_arguments: DATE_SETTER_DAY_ARGUMENT_LIMIT,
        recovers_invalid_date: true,
        legacy_year: true,
    },
    row(Native::DateSetMonth, Native::DateSetUTCMonth, MONTH_COMPONENT, DATE_SETTER_MONTH_ARGUMENT_LIMIT),
    row(Native::DateSetDate, Native::DateSetUTCDate, DAY_COMPONENT, DATE_SETTER_DAY_ARGUMENT_LIMIT),
    row(Native::DateSetHours, Native::DateSetUTCHours, HOUR_COMPONENT, DATE_SETTER_HOUR_ARGUMENT_LIMIT),
    row(Native::DateSetMinutes, Native::DateSetUTCMinutes, MINUTE_COMPONENT, DATE_SETTER_MINUTE_ARGUMENT_LIMIT),
    row(Native::DateSetSeconds, Native::DateSetUTCSeconds, SECOND_COMPONENT, DATE_SETTER_SECOND_ARGUMENT_LIMIT),
    row(
        Native::DateSetMilliseconds,
        Native::DateSetUTCMilliseconds,
        MILLISECOND_COMPONENT,
        DATE_SETTER_MILLISECOND_ARGUMENT_LIMIT,
    ),
];

impl DateSetter {
    pub(super) fn from_native(native: Native) -> Option<Self> {
        DATE_SETTERS.iter().find_map(|row| {
            let utc = row.utc == Some(native);
            (utc || row.local == native).then_some(DateSetter {
                utc,
                start_component: row.start_component,
                maximum_arguments: row.maximum_arguments,
                recovers_invalid_date: row.recovers_invalid_date,
                legacy_year: row.legacy_year,
            })
        })
    }
}
