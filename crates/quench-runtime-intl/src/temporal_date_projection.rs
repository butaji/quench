use crate::temporal_date::{
    ISO_MONTH_CODE_DIGITS, checked_iso_date, iso_days_in_month, iso_days_in_year, iso_is_leap_year,
};
use crate::intl_prelude::*;

use crate::temporal_date_parse::DEFAULT_REFERENCE_ISO_YEAR;

mod plain_month_day;
mod plain_year_month;
use plain_month_day::TemporalPlainMonthDayVm;
use plain_year_month::TemporalPlainYearMonthVm;
use plain_year_month::from::TemporalPlainYearMonthFromVm;
const DEFAULT_REFERENCE_ISO_DAY: u32 = 1;
const MIN_SUPPORTED_ISO_MONTH: i32 = 4;
const MAX_SUPPORTED_ISO_MONTH: i32 = 9;
const BASIC_ISO_YEAR_LENGTH: usize = 4;
const EXTENDED_ISO_YEAR_LENGTH: usize = 7;
const BASIC_ISO_TIME_MINUTES_LENGTH: usize = 4;
const BASIC_ISO_TIME_SECONDS_LENGTH: usize = 6;
/// The argument positions of the constructor's calendar and reference-year or reference-day.
const CALENDAR_ARG_INDEX: usize = 2;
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

#[quench_macros::ext(TemporalDateProjectionVm)]
impl Vm {
    pub(super) fn install_temporal_calendar_projections(
        &mut self,
        p: &ResidualProgram,
        temporal: Value,
    ) -> Result<(), JsError> {
        for (name, native, from, compare, getters, methods, is_month_day) in [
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
        ] {
            let constructor = self.native_with_realm(native, temporal, self.realm.globals);
            self.set_builtin_function_name(constructor, name)?;
            let prototype = self.object();
            if is_month_day {
                self.temporal_plain_month_day_proto = prototype;
            } else {
                self.temporal_plain_year_month_proto = prototype;
            }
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
            self.set_builtin_value_named(prototype, "constructor", constructor)?;
            self.set_builtin_named(p, constructor, "from", from)?;
            self.set_builtin_named(p, constructor, "compare", compare)?;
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
            for (method, native) in methods {
                self.set_builtin_named(p, prototype, method, *native)?;
            }
            if let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::ToStringTag) {
                let tag = self
                    .allocate_string(format!("Temporal.{name}").into());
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
            }
            self.set_builtin_value_named(temporal, name, constructor)?;
        }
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
        match self.heap_reads().get(this) {
            Some(Cell::TemporalPlainMonthDay {
                month,
                day,
                calendar,
                reference_iso_year,
                ..
            }) if is_plain_month_day_native(native) => {
                let (month, day, calendar, reference_iso_year) =
                    (*month, *day, calendar.to_string(), *reference_iso_year);
                return self.temporal_plain_month_day_native(
                    p,
                    native,
                    args,
                    (month, day, calendar, reference_iso_year),
                );
            }
            Some(Cell::TemporalPlainYearMonth {
                year,
                month,
                calendar,
                reference_iso_day,
                ..
            }) if is_plain_year_month_native(native) => {
                let (year, month, calendar, reference_iso_day) =
                    (*year, *month, calendar.to_string(), *reference_iso_day);
                return self.temporal_plain_year_month_native(
                    p,
                    native,
                    args,
                    (year, month, calendar, reference_iso_day),
                );
            }
            _ => {}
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

fn is_plain_month_day_native(native: Native) -> bool {
    matches!(
        native,
        Native::TemporalPlainMonthDayCalendarIdGetter
            | Native::TemporalPlainMonthDayDayGetter
            | Native::TemporalPlainMonthDayMonthCodeGetter
            | Native::TemporalPlainMonthDayEquals
            | Native::TemporalPlainMonthDayToPlainDate
            | Native::TemporalPlainMonthDayWith
            | Native::TemporalPlainMonthDayValueOf
    )
}

fn is_plain_year_month_native(native: Native) -> bool {
    matches!(
        native,
        Native::TemporalPlainYearMonthCalendarIdGetter
            | Native::TemporalPlainYearMonthYearGetter
            | Native::TemporalPlainYearMonthMonthGetter
            | Native::TemporalPlainYearMonthMonthCodeGetter
            | Native::TemporalPlainYearMonthEraGetter
            | Native::TemporalPlainYearMonthEraYearGetter
            | Native::TemporalPlainYearMonthReferenceISODayGetter
            | Native::TemporalPlainYearMonthDaysInMonthGetter
            | Native::TemporalPlainYearMonthDaysInYearGetter
            | Native::TemporalPlainYearMonthMonthsInYearGetter
            | Native::TemporalPlainYearMonthInLeapYearGetter
            | Native::TemporalPlainYearMonthEquals
            | Native::TemporalPlainYearMonthAdd
            | Native::TemporalPlainYearMonthSubtract
            | Native::TemporalPlainYearMonthUntil
            | Native::TemporalPlainYearMonthSince
            | Native::TemporalPlainYearMonthWith
            | Native::TemporalPlainYearMonthValueOf
            | Native::TemporalPlainYearMonthToPlainDate
    )
}

fn parse_plain_month_day_string(
    vm: &mut Vm,
    p: &ResidualProgram,
    text: &str,
) -> Result<(crate::temporal_date::IsoDate, String), JsError> {
    if text.contains(['\u{2212}', 'Z', 'z']) || text.starts_with("-000000") {
        return Err(vm.range_error(p, "Invalid PlainMonthDay".into()));
    }
    if let Some(date) = temporal_date_parse::parse_plain_month_day_string(text) {
        return Ok(date);
    }
    let (local, _, _) = crate::temporal_zoned_date_time::parse_iso_zoned_base(text)
        .ok_or_else(|| vm.range_error(p, "Invalid PlainMonthDay".into()))?;
    use chrono::Datelike;
    let date = checked_iso_date(local.year(), local.month() as i32, local.day() as i32)
        .ok_or_else(|| vm.range_error(p, "Invalid PlainMonthDay".into()))?;
    let calendar = temporal_date_parse::parse_calendar_identifier(text)
        .ok_or_else(|| vm.range_error(p, "Invalid calendar".into()))?;
    Ok((date, calendar))
}

fn parse_plain_year_month_string(
    vm: &mut Vm,
    p: &ResidualProgram,
    text: &str,
) -> Result<(crate::temporal_date::IsoDate, String), JsError> {
    if let Some(date) = temporal_date_parse::parse_plain_date_string(text) {
        validate_plain_year_month_calendar_string(vm, p, text, &date.1)?;
        return Ok(date);
    }
    if let Some((padded, year, month)) = normalize_year_month_date(text) {
        if let Some(date) = temporal_date_parse::parse_plain_date_string(&padded) {
            validate_plain_year_month_calendar_string(vm, p, text, &date.1)?;
            return Ok(date);
        }
        if !text.contains(['Z', 'z'])
            && let Some((local, _, _)) = crate::temporal_zoned_date_time::parse_iso_zoned_base(text)
        {
            use chrono::Datelike;
            let date = checked_iso_date(local.year(), local.month() as i32, 1)
                .ok_or_else(|| vm.range_error(p, "Invalid PlainYearMonth".into()))?;
            let calendar = temporal_date_parse::parse_calendar_identifier(text)
                .ok_or_else(|| vm.range_error(p, "Invalid PlainYearMonth".into()))?;
            validate_plain_year_month_calendar_string(vm, p, text, &calendar)?;
            return Ok((date, calendar));
        }
        if !text.contains(['Z', 'z'])
            && let Ok(parsed) = parse_plain_year_month_boundary(vm, p, text, year, month) {
                validate_plain_year_month_calendar_string(vm, p, text, &parsed.1)?;
                return Ok(parsed);
            }
    }
    Err(vm.range_error(p, "Invalid PlainYearMonth".into()))
}

fn validate_plain_year_month_calendar_string(
    vm: &mut Vm,
    p: &ResidualProgram,
    text: &str,
    calendar: &str,
) -> Result<(), JsError> {
    let base = text.split('[').next().unwrap_or(text);
    if calendar != "iso8601" && !base.contains(['T', 't', ' ']) && base.len() <= BARE_YEAR_MONTH_LENGTH {
        return Err(vm.range_error(p, "Invalid PlainYearMonth".into()));
    }
    Ok(())
}

fn normalize_year_month_date(text: &str) -> Option<(String, i32, u32)> {
    let annotation = text.find('[').unwrap_or(text.len());
    let (base, suffix) = text.split_at(annotation);
    let time_start = base.find(['T', 't', ' ']).unwrap_or(base.len());
    let (date, time) = base.split_at(time_start);
    let (year, month) = year_month_components(date)?;
    let time = normalize_iso_time(time)?;
    Some((
        format!("{year}-{month}-01{time}{suffix}"),
        year.parse().ok()?,
        month.parse().ok()?,
    ))
}

fn normalize_iso_time(time: &str) -> Option<String> {
    if time.is_empty() {
        return Some(String::new());
    }
    let (designator, clock_and_offset) = time.split_at(1);
    let offset_start = clock_and_offset
        .find(['+', '-'])
        .map(|index| index + 1)
        .unwrap_or(time.len());
    let (clock, offset) = time[1..].split_at(offset_start - 1);
    let fraction_start = clock.find(['.', ',']).unwrap_or(clock.len());
    let (clock, fraction) = clock.split_at(fraction_start);
    let clock = match clock.len() {
        BASIC_ISO_TIME_MINUTES_LENGTH => {
            format!("{}:{}", &clock[..2], &clock[2..])
        }
        BASIC_ISO_TIME_SECONDS_LENGTH => {
            format!("{}:{}:{}", &clock[..2], &clock[2..4], &clock[4..])
        }
        _ => clock.to_owned(),
    };
    let offset = normalize_iso_offset(offset)?;
    Some(format!("{designator}{clock}{fraction}{offset}"))
}

fn normalize_iso_offset(offset: &str) -> Option<String> {
    if offset.is_empty() {
        return Some(String::new());
    }
    let (sign, digits) = offset.split_at(1);
    match digits.len() {
        BASIC_ISO_TIME_MINUTES_LENGTH if digits.bytes().all(|byte| byte.is_ascii_digit()) => {
            Some(format!("{sign}{}:{}", &digits[..2], &digits[2..]))
        }
        BASIC_ISO_TIME_SECONDS_LENGTH if digits.bytes().all(|byte| byte.is_ascii_digit()) => Some(format!(
            "{sign}{}:{}:{}",
            &digits[..2],
            &digits[2..4],
            &digits[4..]
        )),
        _ => Some(offset.to_owned()),
    }
}

fn year_month_components(date: &str) -> Option<(&str, &str)> {
    if date.bytes().all(|byte| byte.is_ascii_digit()) {
        return compact_year_month_components(date, BASIC_ISO_YEAR_LENGTH);
    }
    if date.starts_with(['+', '-']) && date[1..].bytes().all(|byte| byte.is_ascii_digit()) {
        return compact_year_month_components(date, EXTENDED_ISO_YEAR_LENGTH);
    }
    let fields = date.split('-').collect::<Vec<_>>();
    match fields.as_slice() {
        ["", year, month] if valid_iso_month(month) => Some((&date[..year.len() + 1], *month)),
        ["", year, month, day] if valid_iso_month(month) && valid_iso_day(day) => {
            Some((&date[..year.len() + 1], *month))
        }
        [year, month] if valid_iso_month(month) => Some((*year, *month)),
        [year, month, day] if valid_iso_month(month) && valid_iso_day(day) => Some((*year, *month)),
        _ => None,
    }
}

fn valid_iso_month(value: &str) -> bool {
    value.len() == ISO_MONTH_CODE_DIGITS && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn valid_iso_day(value: &str) -> bool {
    valid_iso_month(value)
}

/// The year and month of a compact `YYYYMM[DD]` or `±YYYYYYMM[DD]` date whose year is `year_length`
/// characters: the month is the two digits after the year, and an optional day follows.
fn compact_year_month_components(date: &str, year_length: usize) -> Option<(&str, &str)> {
    let month_end = year_length + ISO_MONTH_CODE_DIGITS;
    (date.len() == month_end || date.len() == month_end + ISO_MONTH_CODE_DIGITS)
        .then(|| (&date[..year_length], &date[year_length..month_end]))
}

fn parse_plain_year_month_boundary(
    vm: &mut Vm,
    p: &ResidualProgram,
    text: &str,
    year: i32,
    month: u32,
) -> Result<(crate::temporal_date::IsoDate, String), JsError> {
    let lower_edge = year == crate::temporal_date::MIN_ISO_YEAR && month as i32 == MIN_SUPPORTED_ISO_MONTH;
    let upper_edge = year == crate::temporal_date::MAX_ISO_YEAR && month as i32 == MAX_SUPPORTED_ISO_MONTH;
    if !lower_edge && !upper_edge {
        return Err(vm.range_error(p, "Invalid PlainYearMonth".into()));
    }
    let calendar = if !text.contains('[') {
        "iso8601".to_owned()
    } else {
        temporal_date_parse::parse_calendar_identifier(text)
            .ok_or_else(|| vm.range_error(p, "Invalid PlainYearMonth".into()))?
    };
    Ok((
        crate::temporal_date::IsoDate {
            year,
            month,
            day: DEFAULT_REFERENCE_ISO_DAY,
        },
        calendar,
    ))
}

pub(super) fn to_plain_month_day(
    vm: &mut Vm,
    p: &ResidualProgram,
    this: Value,
) -> Result<Value, JsError> {
    let (year, month, day, calendar) = vm.temporal_plain_date_slots(p, this)?;
    let constructor = vm.native_value(Native::TemporalPlainMonthDay);
    vm.make_plain_month_day_from_iso_date(p, constructor, (year, month, day), calendar, true)
}

pub(super) fn to_plain_year_month(
    vm: &mut Vm,
    p: &ResidualProgram,
    this: Value,
) -> Result<Value, JsError> {
    let (year, month, day, calendar) = vm.temporal_plain_date_slots(p, this)?;
    let reference_iso_day = quench_intl::calendar_fields_from_iso(year, month, day, &calendar)
        .and_then(|fields| {
            quench_intl::calendar_year_month_reference_date(
                fields.year,
                fields.month,
                &calendar,
                false,
            )
        })
        .map_or(DEFAULT_REFERENCE_ISO_DAY, |(_, _, day)| day);
    Ok(vm.allocate_cell(Cell::TemporalPlainYearMonth {
        object: Box::new(Vm::empty_object(vm.temporal_plain_year_month_proto)),
        year,
        month,
        calendar: Box::new(calendar),
        reference_iso_day,
    }))
}

pub(super) fn to_zoned_date_time(
    vm: &mut Vm,
    p: &ResidualProgram,
    this: Value,
    args: &[Value],
) -> Result<Value, JsError> {
    let (year, month, day, calendar) = vm.temporal_plain_date_slots(p, this)?;
    let item = args.first().copied().unwrap_or(Value::UNDEFINED);
    let (time_zone_value, time_value) = if vm.is_object_like(item) {
        let time_zone_atom = vm.intern_atom("timeZone");
        let time_zone = vm.get_property(p, item, time_zone_atom)?;
        if time_zone.is_undefined() {
            return Err(vm.type_error(p, "Invalid time zone".into()));
        }
        let plain_time_atom = vm.intern_atom("plainTime");
        let plain_time = vm.get_property(p, item, plain_time_atom)?;
        (time_zone, plain_time)
    } else {
        (item, Value::UNDEFINED)
    };
    if time_zone_value.is_undefined() {
        return Err(vm.type_error(p, "Invalid time zone".into()));
    }
    let time_zone = vm.temporal_timezone_id(p, time_zone_value)?;
    let time = if time_value.is_undefined() {
        [0; TIME_OF_DAY_FIELD_COUNT]
    } else {
        crate::temporal_plain_date_time_conversion::to_time(vm, p, time_value)?
    };
    let [hour, minute, second, millisecond, microsecond, nanosecond] = time;
    let mut to_unsigned =
        |field| u32::try_from(field).map_err(|_| vm.range_error(p, "Invalid PlainTime".into()));
    let time = [
        to_unsigned(hour)?,
        to_unsigned(minute)?,
        to_unsigned(second)?,
        to_unsigned(millisecond)?,
        to_unsigned(microsecond)?,
        to_unsigned(nanosecond)?,
    ];
    if time_value.is_undefined() {
        let epoch_nanoseconds = crate::temporal_zoned_date_time::timezone_start_of_day_epoch(
            crate::temporal_date::IsoDate { year, month, day },
            &time_zone,
        )
        .ok_or_else(|| vm.range_error(p, "Invalid ZonedDateTime".into()))?;
        let temporal_atom = vm.intern_atom("Temporal");
        let temporal = vm.get_property(p, vm.realm.globals, temporal_atom)?;
        let constructor_atom = vm.intern_atom("ZonedDateTime");
        let constructor = vm.get_property(p, temporal, constructor_atom)?;
        return vm.make_temporal_zoned_date_time(
            p,
            constructor,
            crate::temporal_zoned_date_time::ZonedDateTimeRecord {
                epoch_nanoseconds,
                time_zone,
                calendar,
            },
        );
    }
    vm.make_zoned_date_time_from_local(
        p,
        crate::temporal_date::IsoDate { year, month, day },
        time,
        calendar,
        time_zone,
        "compatible",
    )
}

pub(super) fn native(
    vm: &mut Vm,
    p: &ResidualProgram,
    native: Native,
    this: Value,
    args: &[Value],
) -> Result<Value, JsError> {
    if matches!(
        native,
        Native::TemporalPlainMonthDayToLocaleString | Native::TemporalPlainYearMonthToLocaleString
    ) {
        return vm.temporal_to_locale_string(p, this, args);
    }
    let options = match native {
        Native::TemporalPlainMonthDayToString | Native::TemporalPlainYearMonthToString => {
            args.first().copied().unwrap_or(Value::UNDEFINED)
        }
        _ => Value::UNDEFINED,
    };
    if let Some(Cell::TemporalPlainMonthDay {
        month,
        day,
        calendar,
        reference_iso_year,
        ..
    }) = vm.heap_reads().get(this)
    {
        let (month, day, calendar, year) =
            (*month, *day, calendar.to_string(), *reference_iso_year);
        let text = vm.temporal_plain_date_to_string(p, year, month, day, &calendar, options)?;
        let text = if calendar == "iso8601" && !text.contains('[') {
            format!("{month:02}-{day:02}")
        } else {
            text
        };
        return Ok(vm.allocate_string(text.into()));
    }
    if let Some(Cell::TemporalPlainYearMonth {
        year,
        month,
        calendar,
        reference_iso_day,
        ..
    }) = vm.heap_reads().get(this)
    {
        let (year, month, calendar, day) =
            (*year, *month, calendar.to_string(), *reference_iso_day);
        let text = vm.temporal_plain_date_to_string(p, year, month, day, &calendar, options)?;
        let (date, annotation) = text.split_once('[').unwrap_or((&text, ""));
        let month_end = if annotation.is_empty() && calendar == "iso8601" {
            date.rfind('-').unwrap_or(date.len())
        } else {
            date.len()
        };
        let date = &date[..month_end];
        let text = if annotation.is_empty() {
            date.to_owned()
        } else {
            format!("{date}[{annotation}")
        };
        return Ok(vm.allocate_string(text.into()));
    }
    Err(vm.type_error(p, "Invalid Temporal calendar object".into()))
}
