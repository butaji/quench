use crate::intl_prelude::*;
use crate::temporal_date_arithmetic::{
    DURATION_DAYS_FIELD, DURATION_HOURS_FIELD, DURATION_MONTHS_FIELD, DURATION_WEEKS_FIELD,
    DURATION_YEARS_FIELD,
};
use crate::temporal_instant_difference::TEMPORAL_DURATION_FIELDS;
use crate::temporal_instant_format::{DECIMAL_RADIX, MAX_FRACTIONAL_SECOND_DIGITS};
use quench_runtime::units::NANOSECONDS_PER_SECOND;

mod relative;
mod total;
mod round;
mod round_relative;
mod round_zoned;
mod format;
mod units;
pub(crate) mod native;
use relative::{TemporalRelativeDate, TemporalRelativeVm, day_field_duration};
use total::TemporalDurationTotalVm;
use round::TemporalDurationRoundVm;
use round_relative::TemporalDurationRoundRelativeVm;
use round_zoned::TemporalDurationRoundZonedVm;
use format::*;
use units::*;


const DURATION_MINUTES_FIELD: usize = 5;
const DURATION_SECONDS_FIELD: usize = 6;
const DURATION_MILLISECONDS_FIELD: usize = 7;
const DURATION_MICROSECONDS_FIELD: usize = 8;
const DURATION_NANOSECONDS_FIELD: usize = 9;
const DURATION_FIELD_READ_ORDER: [usize; TEMPORAL_DURATION_FIELDS] = [3, 4, 8, 7, 5, 1, 9, 6, 2, 0];
const DURATION_FIELDS: [&str; TEMPORAL_DURATION_FIELDS] = [
    "years",
    "months",
    "weeks",
    "days",
    "hours",
    "minutes",
    "seconds",
    "milliseconds",
    "microseconds",
    "nanoseconds",
];
const DURATION_GETTERS: [Native; TEMPORAL_DURATION_FIELDS] = [
    Native::TemporalDurationYearsGetter,
    Native::TemporalDurationMonthsGetter,
    Native::TemporalDurationWeeksGetter,
    Native::TemporalDurationDaysGetter,
    Native::TemporalDurationHoursGetter,
    Native::TemporalDurationMinutesGetter,
    Native::TemporalDurationSecondsGetter,
    Native::TemporalDurationMillisecondsGetter,
    Native::TemporalDurationMicrosecondsGetter,
    Native::TemporalDurationNanosecondsGetter,
];
const DURATION_DATE_FIELD_LIMIT: f64 = 4_294_967_295.0;
const DURATION_TOTAL_TIME_LIMIT_NANOS: i128 =
    quench_runtime::units::MAX_SAFE_INTEGER_I128 * 1_000_000_000 + 999_999_999;
const DURATION_TOTAL_DECIMAL_DIGITS: usize = 32;
const DURATION_ROUNDING_INCREMENT_LIMIT: f64 = 1_000_000_000.0;
const DURATION_DAYS_PER_WEEK: i128 = 7;
const DURATION_ROUNDING_MODE_NAMES: [&str; 9] = [
    "ceil",
    "floor",
    "expand",
    "trunc",
    "halfCeil",
    "halfFloor",
    "halfExpand",
    "halfTrunc",
    "halfEven",
];
const DURATION_ROUNDING_INCREMENT_LIMITS: [f64; 6] = [24.0, 60.0, 60.0, 1_000.0, 1_000.0, 1_000.0];
const DURATION_TIME_NANOSECOND_SCALES: [i128; 7] = [
    86_400_000_000_000,
    3_600_000_000_000,
    60_000_000_000,
    1_000_000_000,
    1_000_000,
    1_000,
    1,
];

pub(crate) mod now;
use now::TemporalNowVm;

#[quench_macros::ext(TemporalVm)]
impl Vm {
    pub(super) fn install_temporal(&mut self, p: &ResidualProgram) -> Result<(), JsError> {
        let temporal = self.object();
        let duration =
            self.native_with_realm(Native::TemporalDuration, temporal, self.realm.globals);
        self.set_builtin_function_name(duration, "Duration")?;
        let prototype = self.object();
        self.set_builtin_value_named(duration, "prototype", prototype)?;
        self.lock_temporal_constructor_prototype(duration)?;
        self.set_builtin_value_named(prototype, "constructor", duration)?;
        self.install_builtin_to_string_tag(prototype, "Temporal.Duration")?;
        for (name, native) in [
            ("from", Native::TemporalDurationFrom),
            ("compare", Native::TemporalDurationCompare),
        ] {
            self.set_builtin_named(p, duration, name, native)?;
        }
        self.install_duration_getters(prototype)?;
        self.install_duration_methods(p, prototype)?;
        self.set_builtin_value_named(temporal, "Duration", duration)?;
        self.install_builtin_to_string_tag(temporal, "Temporal")?;
        self.install_temporal_now(p, temporal)?;
        self.install_temporal_plain_time(p, temporal)?;
        self.install_temporal_plain_date(p, temporal)?;
        self.install_temporal_calendar_projections(p, temporal)?;
        self.install_temporal_plain_date_time(p, temporal)?;
        self.install_temporal_instant(p, temporal)?;
        self.install_temporal_zoned_date_time(p, temporal)?;
        self.set_builtin_value_named(self.realm.globals, "Temporal", temporal)
    }

    fn install_duration_getters(&mut self, prototype: Value) -> Result<(), JsError> {
        let getters = DURATION_FIELDS
            .into_iter()
            .zip(DURATION_GETTERS)
            .chain([
                ("sign", Native::TemporalDurationSignGetter),
                ("blank", Native::TemporalDurationBlankGetter),
            ]);
        for (name, native) in getters {
            let getter = self.native_value(native);
            self.set_builtin_function_name(getter, &format!("get {name}"))?;
            let name_atom = self.intern_atom(name);
            self.set_property_with_attributes(
                prototype,
                name_atom,
                Value::UNDEFINED,
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessor: true,
                    getter: Some(getter),
                    setter: None,
                },
            )?;
        }
        Ok(())
    }

    fn install_duration_methods(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
    ) -> Result<(), JsError> {
        for (name, native) in [
            ("toString", Native::TemporalDurationToString),
            ("toLocaleString", Native::TemporalToLocaleString),
            ("toJSON", Native::TemporalDurationToJSON),
            ("valueOf", Native::TemporalDurationValueOf),
            ("add", Native::TemporalDurationAdd),
            ("subtract", Native::TemporalDurationSubtract),
            ("with", Native::TemporalDurationWith),
            ("abs", Native::TemporalDurationAbs),
            ("negated", Native::TemporalDurationNegated),
            ("total", Native::TemporalDurationTotal),
            ("round", Native::TemporalDurationRound),
        ] {
            self.set_builtin_named(p, prototype, name, native)?;
        }
        Ok(())
    }

    fn lock_temporal_constructor_prototype(&mut self, constructor: Value) -> Result<(), JsError> {
        let prototype = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        Ok(())
    }

    pub(super) fn temporal_duration_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let mut fields = [0.0; TEMPORAL_DURATION_FIELDS];
        for (index, field) in fields.iter_mut().enumerate() {
            let value = args.get(index).copied().unwrap_or(Value::UNDEFINED);
            let number = if value.is_undefined() {
                0.0
            } else {
                self.to_number(p, value)?
            };
            if !number.is_finite() || number.fract() != 0.0 {
                return Err(self.range_error(p, "Duration fields must be integral".into()));
            }
            *field = if number == 0.0 { 0.0 } else { number };
        }
        self.validate_duration_fields(p, &fields)?;
        Ok(self.allocate_cell(Cell::TemporalDuration {
            object: Box::new(Self::empty_object(self.object_proto)),
            fields: Box::new(fields),
        }))
    }

    pub(super) fn validate_duration_fields(
        &mut self,
        p: &ResidualProgram,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
    ) -> Result<(), JsError> {
        if fields
            .iter()
            .any(|value| !value.is_finite() || value.fract() != 0.0)
        {
            return Err(self.range_error(p, "Duration fields must be integral".into()));
        }
        let sign = fields
            .iter()
            .find(|value| **value != 0.0)
            .map_or(0.0, |value| value.signum());
        if fields
            .iter()
            .any(|value| *value != 0.0 && value.signum() != sign)
        {
            return Err(self.range_error(p, "Duration fields must have a consistent sign".into()));
        }
        if fields[..DURATION_DAYS_FIELD]
            .iter()
            .any(|value| value.abs() > DURATION_DATE_FIELD_LIMIT)
            || duration_total_time_out_of_range(&fields[DURATION_DAYS_FIELD..])
        {
            return Err(self.range_error(p, "Duration time is outside the supported range".into()));
        }
        Ok(())
    }

    pub(super) fn duration_fields(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<[f64; TEMPORAL_DURATION_FIELDS], JsError> {
        match self.heap_reads().get(value) {
            Some(Cell::TemporalDuration { fields, .. }) => Ok(**fields),
            _ => Err(self.type_error(
                p,
                "Temporal.Duration method called on incompatible receiver".into(),
            )),
        }
    }

    pub(super) fn duration_record(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<[f64; TEMPORAL_DURATION_FIELDS], JsError> {
        if let Some(Cell::TemporalDuration { fields, .. }) = self.heap_reads().get(value) {
            return Ok(**fields);
        }
        if let Some(text) = self.heap_reads().string(value) {
            return quench_temporal::parse_duration(text.host_string())
                .ok_or_else(|| self.range_error(p, "Invalid duration string".into()));
        }
        if !self.is_object_like(value) {
            return Err(
                self.type_error(p, "Duration-like value must be an object or string".into())
            );
        }
        let mut fields = [0.0; TEMPORAL_DURATION_FIELDS];
        let mut present = false;
        let read_order = DURATION_FIELD_READ_ORDER;
        for index in read_order {
            let atom = self.intern_atom(DURATION_FIELDS[index]);
            let value = self.get_property(p, value, atom)?;
            if value.is_undefined() {
                continue;
            }
            present = true;
            let number = self.to_number(p, value)?;
            fields[index] = number;
        }
        if !present {
            return Err(self.type_error(p, "Duration requires at least one field".into()));
        }
        Ok(fields)
    }

    pub(super) fn make_temporal_duration(
        &mut self,
        p: &ResidualProgram,
        fields: [f64; TEMPORAL_DURATION_FIELDS],
    ) -> Result<Value, JsError> {
        let temporal_atom = self.intern_atom("Temporal");
        let temporal = self.get_property(p, self.realm.globals, temporal_atom)?;
        let duration_atom = self.intern_atom("Duration");
        let constructor = self.get_property(p, temporal, duration_atom)?;
        let prototype_atom = self.prototype_atom();
        let prototype = self.get_property(p, constructor, prototype_atom)?;
        let value = self.allocate_cell(Cell::TemporalDuration {
            object: Box::new(Self::empty_object(self.object_proto)),
            fields: Box::new(fields),
        });
        if let Some(Cell::TemporalDuration { object, .. }) = self.library_cell_mut(value) {
            object.set_proto(prototype);
        }
        Ok(value)
    }

    fn duration_time_nanos(&self, fields: &[f64; TEMPORAL_DURATION_FIELDS]) -> i128 {
        fields[DURATION_DAYS_FIELD..]
            .iter()
            .zip(DURATION_TIME_NANOSECOND_SCALES)
            .map(|(value, scale)| *value as i128 * scale)
            .sum()
    }

}
