//! The calendar fields a `with` call or a property bag supplies. Every Temporal type reads them
//! through `read_calendar_bag`, in the order its spec reads them, and resolves a `with` call's year
//! and monthCode through `resolve_with`.

use crate::intl_prelude::*;
use crate::option_read::{first_defined_option, read_option};

/// One calendar field a property bag can supply. Its name is the bag property it is read from.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum BagKey {
    Day,
    Era,
    EraYear,
    Month,
    MonthCode,
    Year,
}

impl BagKey {
    fn name(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Era => "era",
            Self::EraYear => "eraYear",
            Self::Month => "month",
            Self::MonthCode => "monthCode",
            Self::Year => "year",
        }
    }
}

/// The keys a type's bag accepts, in the order the spec reads them. The order is observable: each
/// property is a getter that test262 counts.
pub(crate) type FieldSet = &'static [BagKey];

/// PlainDate.with: day, era, eraYear, month, monthCode, year.
pub(crate) const DATE_FIELDS: FieldSet = &[
    BagKey::Day,
    BagKey::Era,
    BagKey::EraYear,
    BagKey::Month,
    BagKey::MonthCode,
    BagKey::Year,
];

/// PlainYearMonth.with: era, eraYear, month, monthCode, year.
pub(crate) const YEAR_MONTH_FIELDS: FieldSet = &[
    BagKey::Era,
    BagKey::EraYear,
    BagKey::Month,
    BagKey::MonthCode,
    BagKey::Year,
];

/// The era fields of a bag.
const ERA_FIELDS: FieldSet = &[BagKey::Era, BagKey::EraYear];

/// The calendar fields a `with` call or a bag supplies. A field the bag does not supply is `None`.
#[derive(Default)]
pub(crate) struct CalendarChanges {
    pub(crate) year: Option<i32>,
    pub(crate) month: Option<i32>,
    pub(crate) month_code: Option<String>,
    pub(crate) day: Option<i32>,
    pub(crate) era: Option<String>,
    pub(crate) era_year: Option<i32>,
}

impl CalendarChanges {
    /// Whether the bag supplies none of the calendar fields.
    pub(crate) fn is_empty(&self) -> bool {
        self.year.is_none()
            && self.month.is_none()
            && self.month_code.is_none()
            && self.day.is_none()
            && self.era.is_none()
            && self.era_year.is_none()
    }
}

#[quench_macros::ext(CalendarBagVm)]
impl Vm {
    /// Reads the calendar fields of `bag` that `fields` names, in that order. The era fields are
    /// read only in a calendar that has eras.
    pub(crate) fn read_calendar_bag(
        &mut self,
        p: &ResidualProgram,
        bag: Value,
        calendar: CalendarId,
        fields: FieldSet,
    ) -> Result<CalendarChanges, JsError> {
        let mut changes = CalendarChanges::default();
        for &key in fields {
            if matches!(key, BagKey::Era | BagKey::EraYear)
                && !quench_intl::calendar_uses_eras(calendar)
            {
                continue;
            }
            let value = read_option(self, p, bag, key.name())?;
            match key {
                BagKey::Day => changes.day = self.plain_date_optional_integer(p, value)?,
                BagKey::Month => changes.month = self.plain_date_optional_integer(p, value)?,
                BagKey::Year => changes.year = self.plain_date_optional_integer(p, value)?,
                BagKey::EraYear => {
                    changes.era_year = self.plain_date_optional_integer(p, value)?;
                }
                BagKey::Era => changes.era = self.optional_bag_text(p, value)?,
                BagKey::MonthCode => changes.month_code = self.optional_bag_text(p, value)?,
            }
        }
        Ok(changes)
    }

    /// The era and era year a bag supplies, in a calendar that has eras.
    pub(crate) fn read_calendar_era_fields(
        &mut self,
        p: &ResidualProgram,
        bag: Value,
        calendar: CalendarId,
    ) -> Result<(Option<String>, Option<i32>), JsError> {
        let changes = self.read_calendar_bag(p, bag, calendar, ERA_FIELDS)?;
        Ok((changes.era, changes.era_year))
    }

    /// The text of a bag property, `None` when the property is undefined.
    fn optional_bag_text(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Option<String>, JsError> {
        if value.is_undefined() {
            return Ok(None);
        }
        Ok(Some(self.to_string(p, value)?))
    }

    /// Rejects a `with` bag that is not a plain object, or that carries a calendar or time zone.
    pub(crate) fn validate_with_bag(
        &mut self,
        p: &ResidualProgram,
        changes: Value,
    ) -> Result<(), JsError> {
        self.reject_non_plain_with_bag(p, changes)?;
        if first_defined_option(self, p, changes, &["calendar", "timeZone"])?.is_some() {
            return Err(self.type_error(p, "Invalid fields".into()));
        }
        Ok(())
    }

    /// The year a `with` call ends with: the year it supplies, else the base year, else the year
    /// its era names. A `with` that names no month and moves the year keeps the base monthCode.
    pub(crate) fn resolve_with(
        &mut self,
        p: &ResidualProgram,
        calendar: CalendarId,
        (base_year, base_month_code): (i32, Option<&str>),
        changes: &mut CalendarChanges,
    ) -> Result<i32, JsError> {
        let year = match changes.year {
            Some(year) => year,
            None if changes.era.is_none() && changes.era_year.is_none() => base_year,
            None => self.resolve_calendar_year(
                p,
                calendar,
                None,
                changes.era.as_deref(),
                changes.era_year,
            )?,
        };
        if changes.month.is_none() && changes.month_code.is_none() && year != base_year {
            changes.month_code = base_month_code.map(str::to_owned);
        }
        Ok(year)
    }
}
