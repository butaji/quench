//! The calendar getters of the Temporal values that carry a calendar. Each getter answers from a
//! `CalendarView`: the ISO date of its receiver, the receiver's calendar, and the calendar fields of
//! that date. Each type reads its view its own way (`temporal_*_view`); the getters are written once,
//! here.

use crate::intl_prelude::*;
use crate::temporal_date::{
    ISO_DAYS_PER_WEEK, ISO_MONTH_CODE_DIGITS, ISO_MONTHS_PER_YEAR, IsoDate, LONGEST_ISO_MONTH_DAYS,
    iso_day_of_week, iso_day_of_year, iso_days_in_month, iso_days_in_year, temporal_iso_week,
};

/// The ISO date of a receiver, its calendar, and the calendar fields of that date.
pub struct CalendarView {
    pub(crate) iso: IsoDate,
    pub(crate) calendar: CalendarId,
    pub(crate) fields: Option<quench_intl::CalendarDate>,
}

impl CalendarView {
    /// The view of an ISO date in `calendar`, with the calendar fields of that date read once.
    pub(crate) fn new(iso: IsoDate, calendar: CalendarId) -> Self {
        let fields = quench_intl::calendar_fields_from_iso(iso.year, iso.month, iso.day, calendar);
        Self {
            iso,
            calendar,
            fields,
        }
    }

    fn year(&self) -> i32 {
        self.fields
            .as_ref()
            .map_or(self.iso.year, |fields| fields.year)
    }

    fn month(&self) -> u32 {
        self.fields
            .as_ref()
            .map_or(self.iso.month, |fields| fields.month)
    }

    fn day(&self) -> u32 {
        self.fields
            .as_ref()
            .map_or(self.iso.day, |fields| fields.day)
    }

    fn month_code(&self) -> String {
        self.fields.as_ref().map_or_else(
            || format!("M{:0width$}", self.iso.month, width = ISO_MONTH_CODE_DIGITS),
            |fields| fields.month_code.clone(),
        )
    }

    fn era(&self) -> Option<String> {
        self.fields.as_ref().and_then(|fields| fields.era.clone())
    }

    fn era_year(&self) -> Option<i32> {
        self.fields.as_ref().and_then(|fields| fields.era_year)
    }

    fn day_of_year(&self) -> u32 {
        self.fields
            .as_ref()
            .map_or_else(|| iso_day_of_year(self.iso), |fields| fields.day_of_year)
    }

    fn iso_week(&self) -> Option<(i32, i32)> {
        temporal_iso_week(self.iso, self.calendar)
    }

    fn days_in_month(&self) -> u32 {
        self.fields.as_ref().map_or_else(
            || {
                iso_days_in_month(self.iso.year, self.iso.month as i32)
                    .unwrap_or(LONGEST_ISO_MONTH_DAYS) as u32
            },
            |fields| fields.days_in_month,
        )
    }

    fn days_in_year(&self) -> u32 {
        self.fields.as_ref().map_or_else(
            || iso_days_in_year(self.iso.year),
            |fields| fields.days_in_year,
        )
    }

    fn months_in_year(&self) -> u32 {
        self.fields
            .as_ref()
            .map_or(ISO_MONTHS_PER_YEAR as u32, |fields| fields.months_in_year)
    }

    fn in_leap_year(&self) -> bool {
        self.fields.as_ref().map_or_else(
            || quench_temporal::is_leap_year(self.iso.year),
            |fields| fields.is_leap_year,
        )
    }
}

/// The calendar getters: one variant per getter of a calendar-carrying Temporal value.
#[derive(Clone, Copy)]
pub enum CalendarGetter {
    CalendarId,
    Year,
    Month,
    MonthCode,
    Day,
    Era,
    EraYear,
    DayOfWeek,
    DayOfYear,
    WeekOfYear,
    YearOfWeek,
    DaysInWeek,
    DaysInMonth,
    DaysInYear,
    MonthsInYear,
    InLeapYear,
}

/// The getter that a row table names for `call`. A table is a list of groups of `(native, getter)`
/// rows; a family shares a group by referencing it.
pub(crate) fn getter_row<N: Copy + PartialEq, G: Copy>(rows: &[&[(N, G)]], call: N) -> Option<G> {
    rows.iter()
        .flat_map(|group| group.iter())
        .find(|(native, _)| *native == call)
        .map(|&(_, getter)| getter)
}

/// The getter that a row table names for `call`, for a native its route has already matched to the table.
pub(crate) fn known_getter<N: Copy + PartialEq, G: Copy>(rows: &[&[(N, G)]], call: N) -> G {
    getter_row(rows, call)
        .unwrap_or_else(|| unreachable!("the route families before this one route their natives"))
}

#[quench_macros::ext(CalendarGettersVm)]
impl Vm {
    /// Answers the calendar getter that `rows` names for `call`, from the view that `view_of` reads of `this`.
    pub(crate) fn calendar_route<N: Copy + PartialEq>(
        &mut self,
        p: &ResidualProgram,
        rows: &[&[(N, CalendarGetter)]],
        call: N,
        this: Value,
        view_of: fn(&mut Vm, &ResidualProgram, Value) -> Result<CalendarView, JsError>,
    ) -> Result<Value, JsError> {
        let getter = known_getter(rows, call);
        self.calendar_getter(p, this, getter, view_of)
    }

    /// Answers `getter` of a receiver, from the view that `view_of` reads of it.
    pub(crate) fn calendar_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        getter: CalendarGetter,
        view_of: fn(&mut Vm, &ResidualProgram, Value) -> Result<CalendarView, JsError>,
    ) -> Result<Value, JsError> {
        let view = view_of(self, p, this)?;
        Ok(match getter {
            CalendarGetter::CalendarId => self.calendar_text(Some(view.calendar.name().to_owned())),
            CalendarGetter::MonthCode => self.calendar_text(Some(view.month_code())),
            CalendarGetter::Era => self.calendar_text(view.era()),
            CalendarGetter::Year => number(view.year()),
            CalendarGetter::Month => number(view.month()),
            CalendarGetter::Day => number(view.day()),
            CalendarGetter::EraYear => optional_number(view.era_year()),
            _ => period_answer(&view, getter),
        })
    }

    /// A text answer, or `undefined` when the calendar has none.
    fn calendar_text(&mut self, text: Option<String>) -> Value {
        match text {
            Some(text) => self.allocate_string(text.into()),
            None => Value::UNDEFINED,
        }
    }
}

/// The week, day-count and leap answers of a view: the getters past `EraYear`.
fn period_answer(view: &CalendarView, getter: CalendarGetter) -> Value {
    match getter {
        CalendarGetter::DayOfWeek => number(iso_day_of_week(view.iso)),
        CalendarGetter::DayOfYear => number(view.day_of_year()),
        CalendarGetter::WeekOfYear => optional_number(view.iso_week().map(|(week, _)| week)),
        CalendarGetter::YearOfWeek => optional_number(view.iso_week().map(|(_, year)| year)),
        CalendarGetter::DaysInWeek => Value::number(ISO_DAYS_PER_WEEK as f64),
        CalendarGetter::DaysInMonth => number(view.days_in_month()),
        CalendarGetter::DaysInYear => number(view.days_in_year()),
        CalendarGetter::MonthsInYear => number(view.months_in_year()),
        CalendarGetter::InLeapYear => boolean(view.in_leap_year()),
        _ => unreachable!("calendar_getter answers its date getters before the period getters"),
    }
}

fn number<T: Into<f64>>(value: T) -> Value {
    Value::number(value.into())
}

fn optional_number<T: Into<f64>>(value: Option<T>) -> Value {
    value.map_or(Value::UNDEFINED, number)
}

fn boolean(value: bool) -> Value {
    if value { Value::TRUE } else { Value::FALSE }
}
