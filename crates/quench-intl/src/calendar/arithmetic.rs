use icu_calendar::{
    AnyCalendar, AnyCalendarKind, Date,
    cal::Iso,
    options::{DateAddOptions, DateDifferenceOptions, DateDurationUnit, Overflow as IcuOverflow},
    types::{DateDuration, Month},
};
use quench_temporal::Overflow;

use super::endpoints::temporal_endpoint_iso;
use super::*;

pub fn calendar_date_add(
    date: (i32, u32, u32),
    duration: (i64, i64, i64, i64),
    calendar: CalendarId,
    overflow: Overflow,
) -> Option<(i32, u32, u32)> {
    if matches!(calendar, CalendarId::Iso8601 | CalendarId::Gregory) {
        let result = quench_temporal::add_iso_date(
            quench_temporal::IsoDate {
                year: date.0,
                month: date.1,
                day: date.2,
            },
            duration,
            overflow,
        )?;
        return Some((result.year, result.month, result.day));
    }
    let kind = calendar_kind(calendar)?;
    let values = [duration.0, duration.1, duration.2, duration.3];
    if values.iter().all(|value| *value == 0) {
        return Some(date);
    }
    let duration = icu_date_duration(values)?;
    let mut options = DateAddOptions::default();
    options.overflow = Some(if overflow == Overflow::Constrain {
        IcuOverflow::Constrain
    } else {
        IcuOverflow::Reject
    });
    let result = iso_to_calendar(date, kind)?
        .try_added_with_options(duration, options)
        .ok()?
        .to_calendar(Iso);
    Some(iso_triple(&result))
}

/// Signed components of a non-zero duration, all of one sign.
fn icu_date_duration(values: [i64; 4]) -> Option<DateDuration> {
    let is_negative = values.iter().copied().find(|value| *value != 0)? < 0;
    if values
        .iter()
        .any(|value| *value != 0 && (*value < 0) != is_negative)
    {
        return None;
    }
    let [years, months, weeks, days] = values.map(|value| u32::try_from(value.unsigned_abs()).ok());
    Some(DateDuration {
        is_negative,
        years: years?,
        months: months?,
        weeks: weeks?,
        days: days?,
    })
}

pub fn calendar_date_difference(
    start: (i32, u32, u32),
    end: (i32, u32, u32),
    calendar: CalendarId,
    largest_unit: CalendarDifferenceUnit,
    direction: CalendarDifferenceDirection,
) -> Option<(i64, i64, i64, i64)> {
    let kind = if calendar == CalendarId::Iso8601 {
        AnyCalendarKind::Iso
    } else {
        calendar_kind(calendar)?
    };
    let start = iso_to_calendar(start, kind)?;
    let end = iso_to_calendar(end, kind)?;
    let duration = difference_duration(&start, &end, largest_unit)?;
    Some(signed_components(duration, direction))
}

fn difference_duration(
    start: &Date<AnyCalendar>,
    end: &Date<AnyCalendar>,
    largest_unit: CalendarDifferenceUnit,
) -> Option<DateDuration> {
    let mut options = DateDifferenceOptions::default();
    options.largest_unit = Some(match largest_unit {
        CalendarDifferenceUnit::Years => DateDurationUnit::Years,
        CalendarDifferenceUnit::Months => DateDurationUnit::Months,
    });
    match start.try_until_with_options(end, options) {
        Ok(duration) => Some(duration),
        Err(_) => {
            let mut duration = end.try_until_with_options(start, options).ok()?;
            duration.is_negative = !duration.is_negative;
            Some(duration)
        }
    }
}

fn signed_components(
    duration: DateDuration,
    direction: CalendarDifferenceDirection,
) -> (i64, i64, i64, i64) {
    let nonzero =
        duration.years != 0 || duration.months != 0 || duration.weeks != 0 || duration.days != 0;
    let negative = nonzero
        && match direction {
            CalendarDifferenceDirection::Until => duration.is_negative,
            CalendarDifferenceDirection::Since => !duration.is_negative,
        };
    let sign = if negative { -1 } else { 1 };
    (
        i64::from(duration.years) * sign,
        i64::from(duration.months) * sign,
        i64::from(duration.weeks) * sign,
        i64::from(duration.days) * sign,
    )
}

pub fn calendar_date_to_iso_with_overflow(
    year: i32,
    month: u32,
    day: u32,
    calendar: CalendarId,
    overflow: Overflow,
) -> Option<(i32, u32, u32)> {
    if let Some(iso) = temporal_endpoint_iso(year, month, day, calendar) {
        return Some(iso);
    }
    if matches!(calendar, CalendarId::Iso8601 | CalendarId::Gregory) {
        return iso_overflow_date(year, month, day, overflow);
    }
    let kind = calendar_kind(calendar)?;
    let Some(first_month) = Date::try_new(
        year.into(),
        Month::new(1),
        FIRST_DAY_OF_MONTH,
        AnyCalendar::new(kind),
    )
    .ok() else {
        return unprojected_lunisolar_date(year, month, day, overflow, calendar);
    };
    let month = if overflow == Overflow::Constrain {
        month.clamp(FIRST_MONTH_OF_YEAR, u32::from(first_month.months_in_year()))
    } else {
        month
    };
    icu_date_with_overflow(year, month, day, overflow, kind)
}

fn iso_overflow_date(
    year: i32,
    month: u32,
    day: u32,
    overflow: Overflow,
) -> Option<(i32, u32, u32)> {
    let month = if overflow == Overflow::Constrain {
        month.clamp(FIRST_MONTH_OF_YEAR, ISO_MONTHS_PER_YEAR)
    } else {
        month
    };
    let last_day = quench_temporal::days_in_month(year, month)?;
    let day = if overflow == Overflow::Constrain {
        day.clamp(FIRST_DAY_OF_MONTH.into(), last_day)
    } else {
        day
    };
    (day >= FIRST_DAY_OF_MONTH.into()).then_some((year, month, day))
}

fn icu_date_with_overflow(
    year: i32,
    month: u32,
    day: u32,
    overflow: Overflow,
    kind: AnyCalendarKind,
) -> Option<(i32, u32, u32)> {
    let input_month = calendar_input_month(year, month, kind);
    let first_day = Date::try_new(
        year.into(),
        input_month,
        FIRST_DAY_OF_MONTH,
        AnyCalendar::new(kind),
    )
    .ok()?;
    let day = if overflow == Overflow::Constrain {
        day.clamp(
            FIRST_DAY_OF_MONTH.into(),
            u32::from(first_day.days_in_month()),
        )
    } else {
        day
    };
    let date = Date::try_new(
        year.into(),
        input_month,
        day.try_into().ok()?,
        AnyCalendar::new(kind),
    )
    .ok()?;
    Some(iso_triple(&date.to_calendar(Iso)))
}

fn iso_to_calendar(date: (i32, u32, u32), kind: AnyCalendarKind) -> Option<Date<AnyCalendar>> {
    let iso = Date::try_new_iso(date.0, date.1.try_into().ok()?, date.2.try_into().ok()?).ok()?;
    Some(iso.to_calendar(AnyCalendar::new(kind)))
}

fn iso_triple(date: &Date<Iso>) -> (i32, u32, u32) {
    (
        date.year().extended_year(),
        u32::from(date.month().ordinal),
        u32::from(date.day_of_month().0),
    )
}

fn unprojected_lunisolar_date(
    year: i32,
    month: u32,
    day: u32,
    overflow: Overflow,
    calendar: CalendarId,
) -> Option<(i32, u32, u32)> {
    if !matches!(calendar, CalendarId::Chinese | CalendarId::Dangi) {
        return None;
    }
    let month = if overflow == Overflow::Constrain {
        month.clamp(FIRST_MONTH_OF_YEAR, ISO_MONTHS_PER_YEAR)
    } else {
        month
    };
    let last_day = quench_temporal::days_in_month(year, month)?;
    let day = if overflow == Overflow::Constrain {
        day.clamp(FIRST_DAY_OF_MONTH_VALUE, last_day)
    } else {
        day
    };
    (day >= FIRST_DAY_OF_MONTH_VALUE && day <= last_day).then_some((year, month, day))
}

fn calendar_input_month(year: i32, month: u32, kind: AnyCalendarKind) -> Month {
    if !matches!(
        kind,
        AnyCalendarKind::Chinese | AnyCalendarKind::Dangi | AnyCalendarKind::Hebrew
    ) {
        return Month::new(month as u8);
    }
    let leap_ordinal = (1..=ISO_MONTHS_PER_YEAR).find_map(|base| {
        Date::try_new(
            year.into(),
            Month::leap(base as u8),
            FIRST_DAY_OF_MONTH,
            AnyCalendar::new(kind),
        )
        .ok()
        .filter(|date| date.month().leap_status() != icu_calendar::types::LeapStatus::Normal)
        .map(|date| u32::from(date.month().ordinal))
    });
    match leap_ordinal {
        Some(ordinal) if month == ordinal => Month::leap(month.saturating_sub(1) as u8),
        Some(ordinal) if month > ordinal => Month::new(month.saturating_sub(1) as u8),
        _ => Month::new(month as u8),
    }
}
