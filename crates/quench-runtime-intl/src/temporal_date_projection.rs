use crate::intl_prelude::*;
use crate::temporal_date::{ISO_MONTH_CODE_DIGITS, checked_iso_date, iso_days_in_month};

use crate::temporal_date_parse::DEFAULT_REFERENCE_ISO_YEAR;

mod conversions;
mod parse;
mod plain_month_day;
mod plain_year_month;
mod to_string;
pub(super) use conversions::{to_plain_month_day, to_plain_year_month, to_zoned_date_time};
use parse::*;
pub(crate) use plain_month_day::TemporalPlainMonthDayVm;
pub(crate) use plain_year_month::TemporalPlainYearMonthVm;
pub(super) use to_string::native;
const DEFAULT_REFERENCE_ISO_DAY: u32 = 1;
const MIN_SUPPORTED_ISO_MONTH: i32 = 4;
const MAX_SUPPORTED_ISO_MONTH: i32 = 9;
const BASIC_ISO_YEAR_LENGTH: usize = 4;
const EXTENDED_ISO_YEAR_LENGTH: usize = 7;
const BASIC_ISO_TIME_MINUTES_LENGTH: usize = 4;
const BASIC_ISO_TIME_SECONDS_LENGTH: usize = 6;
/// The argument positions of the constructor's calendar and reference-year or reference-day.
pub(crate) const CALENDAR_ARG_INDEX: usize = 2;
const REFERENCE_YEAR_ARG_INDEX: usize = 3;
const REFERENCE_DAY_ARG_INDEX: usize = 3;
use crate::temporal_date::LONGEST_ISO_MONTH_DAYS;
const BARE_YEAR_MONTH_LENGTH: usize = 7;
const TIME_OF_DAY_FIELD_COUNT: usize = 6;

const PLAIN_MONTH_DAY_GETTERS: &[(quench_runtime::bytecode::Atom, Native)] = &[
    (quench_runtime::static_atom!("calendarId"), Native::TemporalPlainMonthDayCalendarIdGetter),
    (quench_runtime::static_atom!("day"), Native::TemporalPlainMonthDayDayGetter),
    (quench_runtime::static_atom!("monthCode"), Native::TemporalPlainMonthDayMonthCodeGetter),
];
const PLAIN_YEAR_MONTH_GETTERS: &[(quench_runtime::bytecode::Atom, Native)] = &[
    (quench_runtime::static_atom!("calendarId"), Native::TemporalPlainYearMonthCalendarIdGetter),
    (quench_runtime::static_atom!("year"), Native::TemporalPlainYearMonthYearGetter),
    (quench_runtime::static_atom!("month"), Native::TemporalPlainYearMonthMonthGetter),
    (quench_runtime::static_atom!("monthCode"), Native::TemporalPlainYearMonthMonthCodeGetter),
    (quench_runtime::static_atom!("era"), Native::TemporalPlainYearMonthEraGetter),
    (quench_runtime::static_atom!("eraYear"), Native::TemporalPlainYearMonthEraYearGetter),
    (quench_runtime::static_atom!("referenceISODay"),
        Native::TemporalPlainYearMonthReferenceISODayGetter,
    ),
    (quench_runtime::static_atom!("daysInMonth"),
        Native::TemporalPlainYearMonthDaysInMonthGetter,
    ),
    (quench_runtime::static_atom!("daysInYear"), Native::TemporalPlainYearMonthDaysInYearGetter),
    (quench_runtime::static_atom!("monthsInYear"),
        Native::TemporalPlainYearMonthMonthsInYearGetter,
    ),
    (quench_runtime::static_atom!("inLeapYear"), Native::TemporalPlainYearMonthInLeapYearGetter),
];
const PLAIN_MONTH_DAY_METHODS: &[(quench_runtime::bytecode::Atom, Native)] = &[
    (quench_runtime::static_atom!("toString"), Native::TemporalPlainMonthDayToString),
    (quench_runtime::static_atom!("toJSON"), Native::TemporalPlainMonthDayToJSON),
    (quench_runtime::static_atom!("toLocaleString"),
        Native::TemporalPlainMonthDayToLocaleString,
    ),
    (quench_runtime::static_atom!("toPlainDate"), Native::TemporalPlainMonthDayToPlainDate),
    (quench_runtime::static_atom!("with"), Native::TemporalPlainMonthDayWith),
    (quench_runtime::static_atom!("equals"), Native::TemporalPlainMonthDayEquals),
    (quench_runtime::static_atom!("valueOf"), Native::TemporalPlainMonthDayValueOf),
];
const PLAIN_YEAR_MONTH_METHODS: &[(quench_runtime::bytecode::Atom, Native)] = &[
    (quench_runtime::static_atom!("toString"), Native::TemporalPlainYearMonthToString),
    (quench_runtime::static_atom!("toJSON"), Native::TemporalPlainYearMonthToJSON),
    (quench_runtime::static_atom!("toLocaleString"),
        Native::TemporalPlainYearMonthToLocaleString,
    ),
    (quench_runtime::static_atom!("add"), Native::TemporalPlainYearMonthAdd),
    (quench_runtime::static_atom!("subtract"), Native::TemporalPlainYearMonthSubtract),
    (quench_runtime::static_atom!("until"), Native::TemporalPlainYearMonthUntil),
    (quench_runtime::static_atom!("since"), Native::TemporalPlainYearMonthSince),
    (quench_runtime::static_atom!("with"), Native::TemporalPlainYearMonthWith),
    (quench_runtime::static_atom!("equals"), Native::TemporalPlainYearMonthEquals),
    (quench_runtime::static_atom!("valueOf"), Native::TemporalPlainYearMonthValueOf),
    (quench_runtime::static_atom!("toPlainDate"), Native::TemporalPlainYearMonthToPlainDate),
];

const CALENDAR_PROJECTIONS: [(
    quench_runtime::bytecode::Atom,
    Native,
    Native,
    Native,
    &[(quench_runtime::bytecode::Atom, Native)],
    &[(quench_runtime::bytecode::Atom, Native)],
    bool,
); 2] = [
    (quench_runtime::static_atom!("PlainMonthDay"),
        Native::TemporalPlainMonthDay,
        Native::TemporalPlainMonthDayFrom,
        Native::TemporalPlainMonthDayCompare,
        PLAIN_MONTH_DAY_GETTERS,
        PLAIN_MONTH_DAY_METHODS,
        true,
    ),
    (quench_runtime::static_atom!("PlainYearMonth"),
        Native::TemporalPlainYearMonth,
        Native::TemporalPlainYearMonthFrom,
        Native::TemporalPlainYearMonthCompare,
        PLAIN_YEAR_MONTH_GETTERS,
        PLAIN_YEAR_MONTH_METHODS,
        false,
    ),
];

#[quench_macros::ext(TemporalDateProjectionVm)]
impl Vm {
    pub(super) fn install_temporal_calendar_projections(
        &mut self,
        p: &ResidualProgram,
        temporal: Value,
    ) -> Result<(), JsError> {
        for (name, native, from, compare, getters, methods, is_month_day) in CALENDAR_PROJECTIONS {
            let constructor = self.native_in(native, temporal, Some(self.realm.globals));
            self.set_builtin_function_name(constructor, name)?;
            let prototype = self.object();
            if is_month_day {
                self.proto.temporal_plain_month_day = prototype;
            } else {
                self.proto.temporal_plain_year_month = prototype;
            }
            self.link_frozen_constructor(constructor, prototype)?;
            self.set_builtin_named(p, constructor, quench_runtime::static_atom!("from"), from)?;
            self.set_builtin_named(p, constructor, quench_runtime::static_atom!("compare"), compare)?;
            self.install_projection_getters(prototype, getters)?;
            for &(method, native) in methods {
                self.set_builtin_named(p, prototype, method, native)?;
            }
            let tag = self.atom_name(name).to_owned();
            self.install_temporal_to_string_tag(prototype, &tag)?;
            self.set_builtin_value_named(temporal, name, constructor)?;
        }
        Ok(())
    }

    fn install_projection_getters(
        &mut self,
        prototype: Value,
        getters: &[(quench_runtime::bytecode::Atom, Native)],
    ) -> Result<(), JsError> {
        for &(property, getter) in getters {
            let getter_value = self.native_value(getter);
            let getter_name = format!("get {}", self.atom_name(property));
            self.set_builtin_function_name(getter_value, getter_name.as_str())?;
            let atom = property;
            self.set_property_with_attributes(
                prototype,
                atom,
                Value::UNDEFINED,
                PropertyAttributes::builtin_accessor(Some(getter_value), None),
            )?;
        }
        Ok(())
    }

    /// The read-only `Symbol.toStringTag` `Temporal.<name>` of a Temporal prototype or namespace.
    pub(crate) fn install_temporal_to_string_tag(
        &mut self,
        target: Value,
        name: &str,
    ) -> Result<(), JsError> {
        let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::ToStringTag) else {
            return Ok(());
        };
        let tag = self.allocate_string(format!("Temporal.{name}").into());
        self.set_symbol_property(target, symbol, tag)?;
        self.set_property_attributes(
            target,
            PropertyKey::symbol(symbol),
            PropertyAttributes::READ_ONLY,
        );
        Ok(())
    }

    fn calendar_argument(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<CalendarId, JsError> {
        if value.is_undefined() {
            return Ok(CalendarId::Iso8601);
        }
        if !self.heap_reads().is_string(value) {
            return Err(self.type_error(p, "Invalid calendar".into()));
        }
        let text = self.to_string(p, value)?;
        temporal_date_parse::parse_calendar_identifier_name(&text)
            .ok_or_else(|| self.range_error(p, "Invalid calendar".into()))
    }

    fn constructor_prototype(
        &mut self,
        p: &ResidualProgram,
        new_target: Value,
        default: Value,
    ) -> Result<Value, JsError> {
        let prototype = self.constructor_prototype_value(p, new_target)?;
        Ok(if self.is_object_like(prototype) {
            prototype
        } else {
            default
        })
    }

    /// The error a PlainMonthDay or PlainYearMonth method raises for a receiver of another kind.
    pub(super) fn incompatible_calendar_receiver(&mut self, p: &ResidualProgram) -> JsError {
        self.type_error(
            p,
            "Temporal calendar method called on incompatible receiver".into(),
        )
    }

    /// PlainMonthDay.compare: orders two PlainMonthDays by month and day.
    pub(super) fn plain_month_day_compare(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let left = self.plain_month_day_from(p, &[args.first().copied().unwrap_or(Value::UNDEFINED)])?;
        let right = self.plain_month_day_from(p, &[args.get(1).copied().unwrap_or(Value::UNDEFINED)])?;
        let (left_month, left_day, _, _) = self.plain_month_day_receiver(p, left)?;
        let (right_month, right_day, _, _) = self.plain_month_day_receiver(p, right)?;
        let ordering = (left_month, left_day).cmp(&(right_month, right_day));
        Ok(Value::number(f64::from(ordering as i8)))
    }

    /// PlainYearMonth.compare: orders two PlainYearMonths by year, month and reference day.
    pub(super) fn plain_year_month_compare(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let left = self.plain_year_month_from(p, &[args.first().copied().unwrap_or(Value::UNDEFINED)])?;
        let right = self.plain_year_month_from(p, &[args.get(1).copied().unwrap_or(Value::UNDEFINED)])?;
        let (left_year, left_month, _, left_day) = self.plain_year_month_receiver(p, left)?;
        let (right_year, right_month, _, right_day) = self.plain_year_month_receiver(p, right)?;
        let ordering = (left_year, left_month, left_day).cmp(&(right_year, right_month, right_day));
        Ok(Value::number(f64::from(ordering as i8)))
    }

    /// Rejects a `with` bag that is not a plain object: an array, or a Temporal object.
    pub(crate) fn reject_non_plain_with_bag(
        &mut self,
        p: &ResidualProgram,
        changes: Value,
    ) -> Result<(), JsError> {
        if !self.is_object_like(changes)
            || self.heap_reads().array(changes).is_some()
            || matches!(
                self.heap_reads().get(changes),
                Some(
                    Cell::TemporalPlainDate { .. }
                        | Cell::TemporalPlainDateTime { .. }
                        | Cell::TemporalPlainMonthDay { .. }
                        | Cell::TemporalPlainYearMonth { .. }
                        | Cell::TemporalZonedDateTime { .. }
                )
            )
        {
            return Err(self.type_error(p, "Invalid fields".into()));
        }
        Ok(())
    }

    pub(super) fn temporal_calendar_property(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<CalendarId, JsError> {
        match self.heap_reads().get(value) {
            None if value.is_undefined() => Ok(CalendarId::Iso8601),
            _ if self.heap_reads().is_string(value) => {
                let text = self.to_string(p, value)?;
                temporal_date_parse::calendar_identifier_from_string(&text)
                    .ok_or_else(|| self.range_error(p, "Invalid calendar".into()))
            }
            Some(Cell::TemporalPlainDate { calendar, .. })
            | Some(Cell::TemporalPlainDateTime { calendar, .. })
            | Some(Cell::TemporalPlainMonthDay { calendar, .. })
            | Some(Cell::TemporalPlainYearMonth { calendar, .. })
            | Some(Cell::TemporalZonedDateTime { calendar, .. }) => Ok(*calendar),
            _ => Err(self.type_error(p, "Invalid calendar".into())),
        }
    }
}
