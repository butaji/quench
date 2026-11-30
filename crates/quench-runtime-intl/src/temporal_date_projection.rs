use crate::temporal_date::{
    ISO_MONTH_CODE_DIGITS, checked_iso_date, iso_days_in_month, iso_days_in_year, iso_is_leap_year,
};
use crate::intl_prelude::*;

use crate::temporal_date_parse::DEFAULT_REFERENCE_ISO_YEAR;

mod conversions;
mod parse;
mod to_string;
mod plain_month_day;
mod plain_year_month;
use plain_month_day::TemporalPlainMonthDayVm;
use plain_year_month::TemporalPlainYearMonthVm;
use plain_year_month::from::TemporalPlainYearMonthFromVm;
pub(super) use conversions::{to_plain_month_day, to_plain_year_month, to_zoned_date_time};
pub(super) use to_string::native;
use parse::*;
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
const LONGEST_ISO_MONTH_DAYS: i32 = 31;
const BARE_YEAR_MONTH_LENGTH: usize = 7;
const TIME_OF_DAY_FIELD_COUNT: usize = 6;

const PLAIN_MONTH_DAY_GETTERS: &[(&str, Native)] = &[
    ("calendarId", Native::TemporalPlainMonthDayCalendarIdGetter),
    ("day", Native::TemporalPlainMonthDayDayGetter),
    ("monthCode", Native::TemporalPlainMonthDayMonthCodeGetter),
];
const PLAIN_YEAR_MONTH_GETTERS: &[(&str, Native)] = &[
    ("calendarId", Native::TemporalPlainYearMonthCalendarIdGetter),
    ("year", Native::TemporalPlainYearMonthYearGetter),
    ("month", Native::TemporalPlainYearMonthMonthGetter),
    ("monthCode", Native::TemporalPlainYearMonthMonthCodeGetter),
    ("era", Native::TemporalPlainYearMonthEraGetter),
    ("eraYear", Native::TemporalPlainYearMonthEraYearGetter),
    (
        "referenceISODay",
        Native::TemporalPlainYearMonthReferenceISODayGetter,
    ),
    (
        "daysInMonth",
        Native::TemporalPlainYearMonthDaysInMonthGetter,
    ),
    ("daysInYear", Native::TemporalPlainYearMonthDaysInYearGetter),
    (
        "monthsInYear",
        Native::TemporalPlainYearMonthMonthsInYearGetter,
    ),
    ("inLeapYear", Native::TemporalPlainYearMonthInLeapYearGetter),
];
const PLAIN_MONTH_DAY_METHODS: &[(&str, Native)] = &[
    ("toString", Native::TemporalPlainMonthDayToString),
    ("toJSON", Native::TemporalPlainMonthDayToJSON),
    (
        "toLocaleString",
        Native::TemporalPlainMonthDayToLocaleString,
    ),
    ("toPlainDate", Native::TemporalPlainMonthDayToPlainDate),
    ("with", Native::TemporalPlainMonthDayWith),
    ("equals", Native::TemporalPlainMonthDayEquals),
    ("valueOf", Native::TemporalPlainMonthDayValueOf),
];
const PLAIN_YEAR_MONTH_METHODS: &[(&str, Native)] = &[
    ("toString", Native::TemporalPlainYearMonthToString),
    ("toJSON", Native::TemporalPlainYearMonthToJSON),
    (
        "toLocaleString",
        Native::TemporalPlainYearMonthToLocaleString,
    ),
    ("add", Native::TemporalPlainYearMonthAdd),
    ("subtract", Native::TemporalPlainYearMonthSubtract),
    ("until", Native::TemporalPlainYearMonthUntil),
    ("since", Native::TemporalPlainYearMonthSince),
    ("with", Native::TemporalPlainYearMonthWith),
    ("equals", Native::TemporalPlainYearMonthEquals),
    ("valueOf", Native::TemporalPlainYearMonthValueOf),
    ("toPlainDate", Native::TemporalPlainYearMonthToPlainDate),
];

const CALENDAR_PROJECTIONS: [(
    &str,
    Native,
    Native,
    Native,
    &[(&str, Native)],
    &[(&str, Native)],
    bool,
); 2] = [
    (
        "PlainMonthDay",
        Native::TemporalPlainMonthDay,
        Native::TemporalPlainMonthDayFrom,
        Native::TemporalPlainMonthDayCompare,
        PLAIN_MONTH_DAY_GETTERS,
        PLAIN_MONTH_DAY_METHODS,
        true,
    ),
    (
        "PlainYearMonth",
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
            let constructor = self.native_with_realm(native, temporal, self.realm.globals);
            self.set_builtin_function_name(constructor, name)?;
            let prototype = self.object();
            if is_month_day {
                self.temporal_plain_month_day_proto = prototype;
            } else {
                self.temporal_plain_year_month_proto = prototype;
            }
            self.link_projection_prototype(constructor, prototype)?;
            self.set_builtin_named(p, constructor, "from", from)?;
            self.set_builtin_named(p, constructor, "compare", compare)?;
            self.install_projection_getters(prototype, getters)?;
            for (method, native) in methods {
                self.set_builtin_named(p, prototype, method, *native)?;
            }
            self.set_projection_tag(prototype, name)?;
            self.set_builtin_value_named(temporal, name, constructor)?;
        }
        Ok(())
    }

    fn link_projection_prototype(
        &mut self,
        constructor: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.set_builtin_value_named(prototype, "constructor", constructor)
    }

    fn install_projection_getters(
        &mut self,
        prototype: Value,
        getters: &[(&str, Native)],
    ) -> Result<(), JsError> {
        for (property, getter) in getters {
            let getter_value = self.native_value(*getter);
            self.set_builtin_function_name(getter_value, &format!("get {property}"))?;
            let atom = self.intern_atom(property);
            self.set_property_with_attributes(
                prototype,
                atom,
                Value::UNDEFINED,
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessor: true,
                    getter: Some(getter_value),
                    setter: None,
                },
            )?;
        }
        Ok(())
    }

    fn set_projection_tag(&mut self, prototype: Value, name: &str) -> Result<(), JsError> {
        let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::ToStringTag) else {
            return Ok(());
        };
        let tag = self.allocate_string(format!("Temporal.{name}").into());
        self.set_symbol_property(prototype, symbol, tag)?;
        self.set_property_attributes(
            prototype,
            PropertyKey::symbol(symbol),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        Ok(())
    }

    pub(super) fn temporal_calendar_projection_construct(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainMonthDay => {
                self.temporal_plain_month_day_construct(p, args, new_target)
            }
            Native::TemporalPlainYearMonth => {
                self.temporal_plain_year_month_construct(p, args, new_target)
            }
            _ => unreachable!("not a Temporal calendar projection constructor"),
        }
    }

    fn calendar_argument(&mut self, p: &ResidualProgram, value: Value) -> Result<String, JsError> {
        if value.is_undefined() {
            return Ok("iso8601".to_owned());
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

    pub(super) fn temporal_calendar_projection_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if matches!(
            native,
            Native::TemporalPlainMonthDayCompare | Native::TemporalPlainYearMonthCompare
        ) {
            return self.temporal_calendar_projection_compare(p, native, args);
        }
        if let Some(result) = self.temporal_calendar_projection_receiver(p, native, this, args) {
            return result;
        }
        if matches!(
            native,
            Native::TemporalPlainMonthDayFrom | Native::TemporalPlainYearMonthFrom
        ) {
            return self.temporal_calendar_projection_from(p, native, args);
        }
        Err(self.type_error(
            p,
            "Temporal calendar method called on incompatible receiver".into(),
        ))
    }

    fn temporal_calendar_projection_receiver(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        match self.heap_reads().get(this) {
            Some(Cell::TemporalPlainMonthDay {
                month,
                day,
                calendar,
                reference_iso_year,
                ..
            }) if is_plain_month_day_native(native) => {
                Some(self.temporal_plain_month_day_native(
                    p,
                    native,
                    args,
                    (*month, *day, calendar.to_string(), *reference_iso_year),
                ))
            }
            Some(Cell::TemporalPlainYearMonth {
                year,
                month,
                calendar,
                reference_iso_day,
                ..
            }) if is_plain_year_month_native(native) => {
                Some(self.temporal_plain_year_month_native(
                    p,
                    native,
                    args,
                    (*year, *month, calendar.to_string(), *reference_iso_day),
                ))
            }
            _ => None,
        }
    }

    fn temporal_calendar_projection_compare(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let from_native = match native {
            Native::TemporalPlainMonthDayCompare => Native::TemporalPlainMonthDayFrom,
            Native::TemporalPlainYearMonthCompare => Native::TemporalPlainYearMonthFrom,
            _ => unreachable!("not a Temporal calendar compare native"),
        };
        let left = self.temporal_calendar_projection_from(
            p,
            from_native,
            &[args.first().copied().unwrap_or(Value::UNDEFINED)],
        )?;
        let right = self.temporal_calendar_projection_from(
            p,
            from_native,
            &[args.get(1).copied().unwrap_or(Value::UNDEFINED)],
        )?;
        self.temporal_calendar_projection_order(left, right, native)
    }

    fn temporal_calendar_projection_order(
        &mut self,
        left: Value,
        right: Value,
        native: Native,
    ) -> Result<Value, JsError> {
        let ordering = match (native, self.heap_reads().get(left), self.heap_reads().get(right)) {
            (
                Native::TemporalPlainMonthDayCompare,
                Some(Cell::TemporalPlainMonthDay {
                    month: lm, day: ld, ..
                }),
                Some(Cell::TemporalPlainMonthDay {
                    month: rm, day: rd, ..
                }),
            ) => (lm, ld).cmp(&(rm, rd)),
            (
                Native::TemporalPlainYearMonthCompare,
                Some(Cell::TemporalPlainYearMonth {
                    year: ly,
                    month: lm,
                    reference_iso_day: ld,
                    ..
                }),
                Some(Cell::TemporalPlainYearMonth {
                    year: ry,
                    month: rm,
                    reference_iso_day: rd,
                    ..
                }),
            ) => (ly, lm, ld).cmp(&(ry, rm, rd)),
            _ => unreachable!("calendar comparison operands are not branded"),
        };
        Ok(Value::number(f64::from(ordering as i8)))
    }

    fn validate_temporal_with_fields(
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
        let calendar_atom = self.intern_atom("calendar");
        let calendar = self.get_property(p, changes, calendar_atom)?;
        let time_zone_atom = self.intern_atom("timeZone");
        let time_zone = self.get_property(p, changes, time_zone_atom)?;
        if !calendar.is_undefined() || !time_zone.is_undefined() {
            return Err(self.type_error(p, "Invalid fields".into()));
        }
        Ok(())
    }

    fn temporal_calendar_projection_from(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let constructor = self.native_value(match native {
            Native::TemporalPlainMonthDayFrom => Native::TemporalPlainMonthDay,
            Native::TemporalPlainYearMonthFrom => Native::TemporalPlainYearMonth,
            _ => unreachable!("not a calendar projection from method"),
        });
        match native {
            Native::TemporalPlainMonthDayFrom => {
                self.temporal_plain_month_day_from(p, constructor, args)
            }
            Native::TemporalPlainYearMonthFrom => {
                self.temporal_plain_year_month_from(p, constructor, args)
            }
            _ => unreachable!("not a calendar projection from method"),
        }
    }

    pub(super) fn temporal_calendar_property(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<String, JsError> {
        match self.heap_reads().get(value) {
            None if value.is_undefined() => Ok("iso8601".into()),
            _ if self.heap_reads().is_string(value)  => {
                let text = self.to_string(p, value)?;
                temporal_date_parse::calendar_identifier_from_string(&text)
                    .ok_or_else(|| self.range_error(p, "Invalid calendar".into()))
            }
            Some(Cell::TemporalPlainDate { calendar, .. })
            | Some(Cell::TemporalPlainDateTime { calendar, .. })
            | Some(Cell::TemporalPlainMonthDay { calendar, .. })
            | Some(Cell::TemporalPlainYearMonth { calendar, .. })
            | Some(Cell::TemporalZonedDateTime { calendar, .. }) => Ok(calendar.to_string()),
            _ => Err(self.type_error(p, "Invalid calendar".into())),
        }
    }
}
