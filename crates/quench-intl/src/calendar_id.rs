//! The ICU calendar each Temporal and Intl calendar identifier computes with.

use crate::locale_data::calendar_alias;
use icu_calendar::AnyCalendarKind;
use quench_temporal::{CalendarId, OptionEnum};

/// The ICU calendar that computes `calendar`, or `None` for the ISO 8601 calendar.
pub(crate) fn calendar_kind(calendar: CalendarId) -> Option<AnyCalendarKind> {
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
        CalendarId::IslamicCivil => AnyCalendarKind::HijriTabularTypeIIFriday,
        CalendarId::IslamicTabular => AnyCalendarKind::HijriTabularTypeIIThursday,
        CalendarId::IslamicUmmAlQura => AnyCalendarKind::HijriUmmAlQura,
        CalendarId::Iso8601 => return None,
        CalendarId::Japanese => AnyCalendarKind::Japanese,
        CalendarId::Persian => AnyCalendarKind::Persian,
        CalendarId::Roc => AnyCalendarKind::Roc,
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
