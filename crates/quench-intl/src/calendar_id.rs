//! The ICU calendar each Temporal and Intl calendar identifier computes with.

use crate::locale_data::calendar_alias;
use icu_calendar::AnyCalendarKind;
use quench_temporal::{CalendarId, OptionEnum};

/// The ICU calendar that computes `calendar`, or `None` for the ISO 8601 calendar.
pub(crate) fn calendar_kind(calendar: CalendarId) -> Option<AnyCalendarKind> {
    solar_kind(calendar)
        .or_else(|| islamic_kind(calendar))
        .or_else(|| other_kind(calendar))
}

/// The kind of the solar and lunisolar calendars that ICU names directly.
fn solar_kind(calendar: CalendarId) -> Option<AnyCalendarKind> {
    Some(match calendar {
        CalendarId::Buddhist => AnyCalendarKind::Buddhist,
        CalendarId::Chinese => AnyCalendarKind::Chinese,
        CalendarId::Coptic => AnyCalendarKind::Coptic,
        CalendarId::Dangi => AnyCalendarKind::Dangi,
        CalendarId::EthiopicAmeteAlem => AnyCalendarKind::EthiopianAmeteAlem,
        CalendarId::Ethiopic => AnyCalendarKind::Ethiopian,
        CalendarId::Gregory => AnyCalendarKind::Gregorian,
        CalendarId::Hebrew => AnyCalendarKind::Hebrew,
        CalendarId::Indian => AnyCalendarKind::Indian,
        _ => return None,
    })
}

/// The kind of the Islamic calendars, each by its own arithmetic or observation.
fn islamic_kind(calendar: CalendarId) -> Option<AnyCalendarKind> {
    Some(match calendar {
        CalendarId::IslamicCivil => AnyCalendarKind::HijriTabularTypeIIFriday,
        CalendarId::IslamicTabular => AnyCalendarKind::HijriTabularTypeIIThursday,
        CalendarId::IslamicUmmAlQura => AnyCalendarKind::HijriUmmAlQura,
        _ => return None,
    })
}

/// The kind of the remaining calendars; the ISO 8601 calendar has none.
fn other_kind(calendar: CalendarId) -> Option<AnyCalendarKind> {
    Some(match calendar {
        CalendarId::Japanese => AnyCalendarKind::Japanese,
        CalendarId::Persian => AnyCalendarKind::Persian,
        CalendarId::Roc => AnyCalendarKind::Roc,
        _ => return None,
    })
}

/// The calendar a locale or Temporal calendar name denotes after alias mapping, or `None` when
/// the name is not a supported calendar.
pub fn calendar_id(value: &str) -> Option<CalendarId> {
    CalendarId::from_spelling(&calendar_alias(value))
}

/// Every calendar identifier's canonical spelling, in alphabetical order.
pub fn calendar_names() -> Vec<&'static str> {
    CalendarId::SPELLINGS
        .iter()
        .map(|(name, _)| *name)
        .collect()
}
