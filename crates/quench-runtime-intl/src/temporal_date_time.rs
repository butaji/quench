use crate::intl_prelude::*;
use crate::temporal_date::{
    IsoDate, LONGEST_ISO_MONTH_DAYS, PLAIN_DATE_DAY_ARGUMENT_INDEX, checked_iso_date,
    iso_day_of_week, iso_day_of_year, iso_days_in_month, iso_days_in_year, iso_is_leap_year,
    temporal_iso_week,
};
use crate::temporal_plain_date_time_conversion::TIME_FIELDS;

pub(crate) mod arithmetic;
pub(crate) mod fields;
pub(crate) mod from;
mod getters;
pub(crate) mod install;
pub(crate) mod native;
mod with;

use self::getters::TemporalDateTimeGettersVm;
use self::with::TemporalDateTimeWithVm;

const MONTH_CODE_DIGITS: usize = 2;
const SECOND_FIELD: usize = 2;
const MILLISECOND_FIELD: usize = 3;
const MICROSECOND_FIELD: usize = 4;
const NANOSECOND_FIELD: usize = 5;
const HOUR_LIMIT: i32 = 23;
const MINUTE_SECOND_LIMIT: i32 = 59;
const SUBSECOND_LIMIT: i32 = 999;
const TIME_COMPONENT_COUNT: usize = TIME_FIELDS.len();
const TIME_LIMIT_BY_FIELD: [i32; TIME_COMPONENT_COUNT] = [
    HOUR_LIMIT,
    MINUTE_SECOND_LIMIT,
    MINUTE_SECOND_LIMIT,
    SUBSECOND_LIMIT,
    SUBSECOND_LIMIT,
    SUBSECOND_LIMIT,
];
const DATE_TIME_TIME_ARGUMENT_START: usize = 3;
const DATE_TIME_CALENDAR_ARGUMENT_INDEX: usize =
    DATE_TIME_TIME_ARGUMENT_START + TIME_COMPONENT_COUNT;
const DATE_TIME_ARGUMENT_COUNT: usize = DATE_TIME_CALENDAR_ARGUMENT_INDEX + 1;

pub(super) struct PlainDateTimeFromFields {
    calendar: String,
    day: Option<i32>,
    month: Option<i32>,
    month_code: Option<i32>,
    year: Option<i32>,
    era: Option<String>,
    era_year: Option<i32>,
    time: [Option<i32>; TIME_COMPONENT_COUNT],
    pub(super) offset: Option<String>,
    pub(super) time_zone: Option<String>,
}

impl PlainDateTimeFromFields {
    pub(super) fn has_zoned_time(&self) -> bool {
        self.time.iter().any(Option::is_some) || self.offset.is_some() || self.time_zone.is_some()
    }
}

#[quench_macros::ext(TemporalDateTimeVm)]
impl Vm {
    pub(super) fn temporal_plain_date_time_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let year = self.plain_date_integer(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let month = self.plain_date_integer(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
        let day = self.plain_date_integer(
            p,
            args.get(PLAIN_DATE_DAY_ARGUMENT_INDEX)
                .copied()
                .unwrap_or(Value::UNDEFINED),
        )?;
        let time = self.read_construct_time(p, args)?;
        let calendar = self.construct_date_time_calendar(
            p,
            args.get(DATE_TIME_CALENDAR_ARGUMENT_INDEX)
                .copied()
                .unwrap_or(Value::UNDEFINED),
        )?;
        let date = checked_iso_date(year, month, day)
            .ok_or_else(|| self.range_error(p, "Invalid PlainDateTime".into()))?;
        self.validate_plain_date_time_time(p, &time)?;
        crate::temporal_plain_date_time_conversion::validate_bounds(
            self, p, date.year, date.month, date.day, time,
        )?;
        let prototype = self.constructor_prototype_value(p, new_target)?;
        let prototype = if self.is_object_like(prototype) {
            prototype
        } else {
            self.prototypes.object_proto
        };
        Ok(self.allocate_plain_date_time(prototype, date, time, calendar))
    }

    /// The six time fields of a PlainDateTime constructor, zero where the argument is absent.
    fn read_construct_time(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<[i32; TIME_COMPONENT_COUNT], JsError> {
        let mut time = [0; TIME_COMPONENT_COUNT];
        for (index, value) in time.iter_mut().enumerate() {
            let argument = args
                .get(DATE_TIME_TIME_ARGUMENT_START + index)
                .copied()
                .unwrap_or(Value::UNDEFINED);
            if !argument.is_undefined() {
                *value = self.plain_date_integer(p, argument)?;
            }
        }
        Ok(time)
    }

    fn allocate_plain_date_time(
        &mut self,
        prototype: Value,
        date: IsoDate,
        time: [i32; TIME_COMPONENT_COUNT],
        calendar: String,
    ) -> Value {
        self.allocate_cell(Cell::TemporalPlainDateTime {
            object: Box::new(Self::empty_object(prototype)),
            date_time: Box::new(quench_runtime::library_surface::IsoDateTimeFields {
                date: (date.year, date.month, date.day),
                time: time.map(|value| value as u32),
            }),
            calendar: Box::new(calendar),
        })
    }

    /// The calendar a PlainDateTime constructor names: ISO 8601 when absent.
    fn construct_date_time_calendar(
        &mut self,
        p: &ResidualProgram,
        calendar: Value,
    ) -> Result<String, JsError> {
        if calendar.is_undefined() {
            Ok("iso8601".to_owned())
        } else if self.heap_reads().is_string(calendar) {
            let value = self.to_string(p, calendar)?;
            crate::temporal_date_parse::parse_calendar_identifier_name(&value)
                .ok_or_else(|| self.range_error(p, "Invalid calendar".into()))
        } else {
            Err(self.type_error(p, "Invalid calendar".into()))
        }
    }

    pub(super) fn validate_plain_date_time_time(
        &mut self,
        p: &ResidualProgram,
        time: &[i32; TIME_COMPONENT_COUNT],
    ) -> Result<(), JsError> {
        let valid = time
            .iter()
            .zip(TIME_LIMIT_BY_FIELD)
            .all(|(value, limit)| (0..=limit).contains(value));
        if valid {
            Ok(())
        } else {
            Err(self.range_error(p, "Invalid PlainDateTime time".into()))
        }
    }

    /// The constructor arguments for a PlainDateTime with the given fields.
    fn plain_date_time_arguments(
        &mut self,
        year: i32,
        month: u32,
        day: u32,
        time: [i32; TIME_COMPONENT_COUNT],
        calendar: String,
    ) -> [Value; DATE_TIME_ARGUMENT_COUNT] {
        let [hour, minute, second, millisecond, microsecond, nanosecond] = time;
        [
            Value::number(f64::from(year)),
            Value::number(f64::from(month)),
            Value::number(f64::from(day)),
            Value::number(f64::from(hour)),
            Value::number(f64::from(minute)),
            Value::number(f64::from(second)),
            Value::number(f64::from(millisecond)),
            Value::number(f64::from(microsecond)),
            Value::number(f64::from(nanosecond)),
            self.allocate_string(calendar.into()),
        ]
    }

    fn make_plain_date_time(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        year: i32,
        month: u32,
        day: u32,
        calendar: String,
        time: [i32; TIME_COMPONENT_COUNT],
    ) -> Result<Value, JsError> {
        let args = self.plain_date_time_arguments(year, month, day, time, calendar);
        self.temporal_plain_date_time_construct(p, &args, constructor)
    }

    fn temporal_plain_date_time_compare(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let constructor = self.temporal_plain_date_time_constructor(p)?;
        let left = self.temporal_plain_date_time_from(
            p,
            constructor,
            &[args.first().copied().unwrap_or(Value::UNDEFINED)],
        )?;
        let right = self.temporal_plain_date_time_from(
            p,
            constructor,
            &[args.get(1).copied().unwrap_or(Value::UNDEFINED)],
        )?;
        let left = self.temporal_plain_date_time_slots(p, left)?;
        let right = self.temporal_plain_date_time_slots(p, right)?;
        let left_key = (left.0.year, left.0.month, left.0.day, left.1);
        let right_key = (right.0.year, right.0.month, right.0.day, right.1);
        let ordering = left_key.cmp(&right_key);
        Ok(Value::number(f64::from(ordering as i8)))
    }

    pub(super) fn temporal_plain_date_time_constructor(
        &mut self,
        p: &ResidualProgram,
    ) -> Result<Value, JsError> {
        let temporal_atom = self.intern_atom("Temporal");
        let temporal = self.get_property(p, self.core.realm.globals, temporal_atom)?;
        let constructor_atom = self.intern_atom("PlainDateTime");
        self.get_property(p, temporal, constructor_atom)
    }

    fn temporal_plain_date_time_equals(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let left = self.temporal_plain_date_time_slots(p, this)?;
        let constructor = self.temporal_plain_date_time_constructor(p)?;
        let other = self.temporal_plain_date_time_from(
            p,
            constructor,
            &[args.first().copied().unwrap_or(Value::UNDEFINED)],
        )?;
        let right = self.temporal_plain_date_time_slots(p, other)?;
        Ok(if left == right {
            Value::TRUE
        } else {
            Value::FALSE
        })
    }

    pub(super) fn temporal_plain_date_time_slots(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<(IsoDate, [u32; 6], String), JsError> {
        match self.heap_reads().get(value) {
            Some(Cell::TemporalPlainDateTime {
                date_time,
                calendar,
                ..
            }) => Ok((
                IsoDate {
                    year: date_time.date.0,
                    month: date_time.date.1,
                    day: date_time.date.2,
                },
                date_time.time,
                calendar.to_string(),
            )),
            _ => Err(self.type_error(
                p,
                "Temporal.PlainDateTime method called on incompatible receiver".into(),
            )),
        }
    }

    fn temporal_plain_date_time_to_zoned_date_time(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (date, time, calendar) = self.temporal_plain_date_time_slots(p, this)?;
        let timezone_value = args.first().copied().unwrap_or(Value::UNDEFINED);
        if timezone_value.is_undefined() {
            return Err(self.type_error(p, "Missing time zone".into()));
        }
        let timezone = self.temporal_timezone_id(p, timezone_value)?;
        let options = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let disambiguation = if options.is_undefined() {
            "compatible"
        } else {
            if !self.is_object_like(options) {
                return Err(self.type_error(p, "Invalid options".into()));
            }
            let key = self.intern_atom("disambiguation");
            let value = self.get_property(p, options, key)?;
            if value.is_undefined() {
                "compatible"
            } else {
                let mode = self.to_string(p, value)?;
                if !crate::temporal_zoned_date_time::DISAMBIGUATION_OPTIONS.contains(&mode.as_str())
                {
                    return Err(self.range_error(p, "Invalid disambiguation".into()));
                }
                return self
                    .make_zoned_date_time_from_local(p, date, time, calendar, timezone, &mode);
            }
        };
        self.make_zoned_date_time_from_local(p, date, time, calendar, timezone, disambiguation)
    }

    pub(super) fn make_zoned_date_time_from_local(
        &mut self,
        p: &ResidualProgram,
        date: crate::temporal_date::IsoDate,
        time: [u32; 6],
        calendar: String,
        timezone: String,
        disambiguation: &str,
    ) -> Result<Value, JsError> {
        let epoch = crate::temporal_zoned_date_time::zoned_local_epoch_from_iso_fields(
            date,
            time,
            &timezone,
            disambiguation,
        )
        .ok_or_else(|| self.range_error(p, "Invalid time zone transition".into()))?;
        if epoch.unsigned_abs() > crate::temporal_zoned_date_time::MAX_EPOCH_NANOSECONDS as u128 {
            return Err(self.range_error(p, "Invalid instant".into()));
        }
        let temporal_atom = self.intern_atom("Temporal");
        let temporal = self.get_property(p, self.core.realm.globals, temporal_atom)?;
        let constructor_atom = self.intern_atom("ZonedDateTime");
        let constructor = self.get_property(p, temporal, constructor_atom)?;
        self.make_temporal_zoned_date_time(
            p,
            constructor,
            crate::temporal_zoned_date_time::ZonedDateTimeRecord {
                epoch_nanoseconds: epoch,
                time_zone: timezone,
                calendar,
            },
        )
    }
}
