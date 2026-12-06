use crate::intl_prelude::*;
use crate::temporal_date_arithmetic::{
    DURATION_DAYS_FIELD, DURATION_HOURS_FIELD, NANOS_PER_DAY, TIME_UNIT_NANOSECOND_SCALES,
};

mod difference;
mod install;
mod string;
mod with;

use self::difference::TemporalPlainTimeDifferenceVm;
use self::install::TemporalPlainTimeInstallVm;
use self::string::TemporalPlainTimeStringVm;
use self::with::TemporalPlainTimeWithVm;

const PLAIN_TIME_FIELDS: [&str; 6] = [
    "hour",
    "minute",
    "second",
    "millisecond",
    "microsecond",
    "nanosecond",
];
const PLAIN_TIME_FIELD_COUNT: usize = 6;
const DEFAULT_DIFFERENCE_LARGEST_UNIT: &str = "hour";
const DEFAULT_DIFFERENCE_SMALLEST_UNIT: &str = "nanosecond";
const DEFAULT_DIFFERENCE_ROUNDING_MODE: &str = "trunc";
const PLAIN_TIME_FRACTIONAL_SECOND_DIGITS: usize = 9;
const PLAIN_TIME_TIME_COMPONENT_WIDTH: usize = 2;
const PLAIN_TIME_MINIMUM: i32 = 0;
const PLAIN_TIME_HOUR_LIMIT: i32 = 23;
const PLAIN_TIME_MINUTE_SECOND_LIMIT: i32 = 59;
const PLAIN_TIME_SUBSECOND_LIMIT: i32 = 999;
const PLAIN_TIME_WITH_FIELDS: [(&str, i32); 6] = [
    ("hour", PLAIN_TIME_HOUR_LIMIT),
    ("microsecond", PLAIN_TIME_SUBSECOND_LIMIT),
    ("millisecond", PLAIN_TIME_SUBSECOND_LIMIT),
    ("minute", PLAIN_TIME_MINUTE_SECOND_LIMIT),
    ("nanosecond", PLAIN_TIME_SUBSECOND_LIMIT),
    ("second", PLAIN_TIME_MINUTE_SECOND_LIMIT),
];
const PLAIN_TIME_SMALLEST_UNITS: [&str; 5] = [
    "minute",
    "second",
    "millisecond",
    "microsecond",
    "nanosecond",
];
const PLAIN_TIME_ROUNDING_MODES: [&str; 9] = [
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
const DECIMAL_BASE: i128 = 10;
pub(crate) const MINUTES_PER_HOUR: i128 = 60;
pub(crate) const SECONDS_PER_MINUTE: i128 = 60;
const HOUR_UNIT: usize = 0;
const MINUTE_UNIT: usize = 1;
const SECOND_UNIT: usize = 2;
const NANOSECOND_UNIT: usize = 5;
/// The scale index and fractional-second digits of each smallest unit `toString` can round to.
const SMALLEST_UNIT_PRECISION: [(&str, usize, usize); 4] = [
    ("minute", MINUTE_UNIT, 0),
    ("second", SECOND_UNIT, 0),
    ("millisecond", 3, 3),
    ("microsecond", 4, 6),
];

#[quench_macros::ext(TemporalPlainTimeVm)]
impl Vm {
    pub(super) fn install_temporal_plain_time(
        &mut self,
        p: &ResidualProgram,
        temporal: Value,
    ) -> Result<(), JsError> {
        let constructor =
            self.native_with_realm(Native::TemporalPlainTime, temporal, self.core.realm.globals);
        self.set_builtin_function_name(constructor, "PlainTime")?;
        let prototype = self.object();
        self.prototypes.temporal_plain_time_proto = prototype;
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        self.set_builtin_named(p, constructor, "compare", Native::TemporalPlainTimeCompare)?;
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
        self.set_builtin_named(p, constructor, "from", Native::TemporalPlainTimeFrom)?;
        self.install_plain_time_methods(p, prototype)?;
        self.install_plain_time_getters(prototype)?;
        self.set_builtin_named(p, prototype, "valueOf", Native::TemporalPlainTimeValueOf)?;
        self.install_plain_time_to_string_tag(prototype)?;
        self.set_builtin_value_named(temporal, "PlainTime", constructor)
    }

    pub(super) fn temporal_plain_time_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let mut time = [0; PLAIN_TIME_FIELD_COUNT];
        for (index, part) in time.iter_mut().enumerate() {
            let value = args.get(index).copied().unwrap_or(Value::UNDEFINED);
            if !value.is_undefined() {
                *part = self.plain_date_integer(p, value)?;
            }
        }
        self.validate_plain_date_time_time(p, &time)?;
        self.temporal_plain_time_object(time)
    }

    pub(super) fn temporal_plain_time_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if native == Native::TemporalPlainTimeValueOf {
            return Err(self.type_error(p, "Cannot convert PlainTime to a number".into()));
        }
        if requires_plain_time_brand(native) && !self.temporal_plain_time_has_brand(this) {
            return Err(self.type_error(p, "Not a PlainTime".into()));
        }
        if native == Native::TemporalPlainTimeCompare {
            return self.temporal_plain_time_compare(p, args);
        }
        if native == Native::TemporalPlainTime {
            return Err(self.type_error(p, "Temporal.PlainTime requires new".into()));
        }
        self.temporal_plain_time_method(p, native, this, args)
    }

    /// The PlainTime getters and methods that follow the brand and constructor checks.
    fn temporal_plain_time_method(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if let Some(name) = plain_time_getter_field(native) {
            return self.temporal_plain_time_getter(p, this, name);
        }
        if matches!(
            native,
            Native::TemporalPlainTimeAdd | Native::TemporalPlainTimeSubtract
        ) {
            return self.temporal_plain_time_add(p, native, this, args);
        }
        if native == Native::TemporalPlainTimeEquals {
            return self.temporal_plain_time_equals(p, this, args);
        }
        if matches!(
            native,
            Native::TemporalPlainTimeUntil | Native::TemporalPlainTimeSince
        ) {
            return self.temporal_plain_time_difference(p, native, this, args);
        }
        self.temporal_plain_time_value_method(p, native, this, args)
    }

    /// The PlainTime methods that format this time or derive a new one from it.
    fn temporal_plain_time_value_method(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if matches!(
            native,
            Native::TemporalPlainTimeToString | Native::TemporalPlainTimeToJSON
        ) {
            let options = if native == Native::TemporalPlainTimeToJSON {
                Value::UNDEFINED
            } else {
                argument_at(args, 0)
            };
            return self.temporal_plain_time_to_string(p, this, options);
        }
        if native == Native::TemporalPlainTimeWith {
            return self.temporal_plain_time_with(p, this, args);
        }
        if native == Native::TemporalPlainTimeRound {
            return self.temporal_plain_time_round(p, this, args);
        }
        self.temporal_plain_time_from(p, native, args)
    }

    fn temporal_plain_time_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        name: &str,
    ) -> Result<Value, JsError> {
        let time = crate::temporal_plain_date_time_conversion::to_time(self, p, this)?;
        let index = PLAIN_TIME_FIELDS
            .iter()
            .position(|field| *field == name)
            .expect("PlainTime getter is a time field");
        Ok(Value::number(f64::from(time[index])))
    }

    fn temporal_plain_time_compare(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let values = [argument_at(args, 0), argument_at(args, 1)];
        if values.iter().any(|value| value.is_undefined()) {
            return Err(self.type_error(p, "Invalid PlainTime".into()));
        }
        let left = crate::temporal_plain_date_time_conversion::to_time(self, p, values[0])?;
        let right = crate::temporal_plain_date_time_conversion::to_time(self, p, values[1])?;
        let ordering = left.cmp(&right);
        Ok(Value::number(f64::from(ordering as i8)))
    }

    fn temporal_plain_time_add(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let duration = self.duration_record(p, argument_at(args, 0))?;
        self.validate_duration_fields(p, &duration)?;
        let direction = if native == Native::TemporalPlainTimeSubtract {
            -1_i128
        } else {
            1_i128
        };
        let duration_nanoseconds = duration[DURATION_DAYS_FIELD] as i128 * NANOS_PER_DAY
            + duration[DURATION_HOURS_FIELD..]
                .iter()
                .zip(TIME_UNIT_NANOSECOND_SCALES)
                .map(|(value, scale)| *value as i128 * scale)
                .sum::<i128>();
        let time = crate::temporal_plain_date_time_conversion::to_time(self, p, this)?;
        let total =
            (time_of_day_nanos(time) + duration_nanoseconds * direction).rem_euclid(NANOS_PER_DAY);
        self.temporal_plain_time_object(plain_time_fields_from_nanoseconds(total))
    }

    fn temporal_plain_time_equals(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = argument_at(args, 0);
        if value.is_undefined() {
            return Err(self.type_error(p, "Invalid PlainTime".into()));
        }
        let time = crate::temporal_plain_date_time_conversion::to_time(self, p, this)?;
        let other = crate::temporal_plain_date_time_conversion::to_time(self, p, value)?;
        Ok(if time == other {
            Value::TRUE
        } else {
            Value::FALSE
        })
    }

    fn temporal_plain_time_round(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let parsed = crate::temporal_instant_round::read_options(self, p, argument_at(args, 0))?;
        let (_, scale) = crate::temporal_instant_round::parse_unit(
            self,
            p,
            parsed.smallest_unit.as_deref(),
            crate::temporal_instant_round::RoundingDomain::PlainTime,
        )?;
        let increment = crate::temporal_instant_round::validate_increment(
            self,
            p,
            parsed.increment,
            scale,
            crate::temporal_instant_round::RoundingDomain::PlainTime,
        )?;
        let mode =
            crate::temporal_instant_round::validate_mode(self, p, parsed.rounding_mode.as_deref())?;
        let time = crate::temporal_plain_date_time_conversion::to_time(self, p, this)?;
        let quantum = scale * increment;
        let rounded =
            (quench_temporal::round_temporal_nanoseconds(time_of_day_nanos(time), quantum, mode)
                * quantum)
                .rem_euclid(NANOS_PER_DAY);
        self.temporal_plain_time_object(plain_time_fields_from_nanoseconds(rounded))
    }

    /// `PlainTime.from`, or the string parse the other PlainTime entry points share.
    fn temporal_plain_time_from(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = argument_at(args, 0);
        if native == Native::TemporalPlainTimeFrom {
            if value.is_undefined() {
                return Err(self.type_error(p, "Invalid time".into()));
            }
            let time = crate::temporal_plain_date_time_conversion::to_time_with_options(
                self,
                p,
                value,
                argument_at(args, 1),
            )?;
            return self.temporal_plain_time_object(time);
        }
        if !self.is_string(value) {
            return Err(self.type_error(p, "Invalid PlainTime".into()));
        }
        let time = crate::temporal_plain_date_time_conversion::parse_time_string(self, p, value)?;
        self.temporal_plain_time_object(time)
    }

    pub(super) fn temporal_plain_time_object(
        &mut self,
        time: [i32; PLAIN_TIME_FIELD_COUNT],
    ) -> Result<Value, JsError> {
        let object = self.allocate_object(Self::empty_object(
            self.prototypes.temporal_plain_time_proto,
        ));
        for (name, value) in PLAIN_TIME_FIELDS.into_iter().zip(time) {
            let atom = self.intern_atom(name);
            self.set_property(object, atom, Value::number(f64::from(value)))?;
        }
        Ok(object)
    }

    fn temporal_plain_time_has_brand(&self, value: Value) -> bool {
        let Some(object) = self.object_data(value) else {
            return false;
        };
        let mut prototype = object.proto();
        while !prototype.is_null() {
            if prototype == self.prototypes.temporal_plain_time_proto {
                return true;
            }
            let Some(object) = self.object_data(prototype) else {
                return false;
            };
            prototype = object.proto();
        }
        false
    }

    /// The string option `name`, or `None` when it is absent.
    fn read_string_option(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        name: &str,
    ) -> Result<Option<String>, JsError> {
        let atom = self.intern_atom(name);
        let value = self.get_property(p, options, atom)?;
        if value.is_undefined() {
            return Ok(None);
        }
        self.to_string(p, value).map(Some)
    }
}

/// Whether a native is a PlainTime method or getter, which needs a PlainTime receiver.
fn requires_plain_time_brand(native: Native) -> bool {
    matches!(
        native,
        Native::TemporalPlainTimeAdd
            | Native::TemporalPlainTimeSubtract
            | Native::TemporalPlainTimeEquals
            | Native::TemporalPlainTimeRound
            | Native::TemporalPlainTimeUntil
            | Native::TemporalPlainTimeSince
            | Native::TemporalPlainTimeToString
            | Native::TemporalPlainTimeToJSON
            | Native::TemporalPlainTimeWith
            | Native::TemporalPlainTimeHourGetter
            | Native::TemporalPlainTimeMinuteGetter
            | Native::TemporalPlainTimeSecondGetter
            | Native::TemporalPlainTimeMillisecondGetter
            | Native::TemporalPlainTimeMicrosecondGetter
            | Native::TemporalPlainTimeNanosecondGetter
    )
}

fn plain_time_getter_field(native: Native) -> Option<&'static str> {
    match native {
        Native::TemporalPlainTimeHourGetter => Some("hour"),
        Native::TemporalPlainTimeMinuteGetter => Some("minute"),
        Native::TemporalPlainTimeSecondGetter => Some("second"),
        Native::TemporalPlainTimeMillisecondGetter => Some("millisecond"),
        Native::TemporalPlainTimeMicrosecondGetter => Some("microsecond"),
        Native::TemporalPlainTimeNanosecondGetter => Some("nanosecond"),
        _ => None,
    }
}

/// The argument at `index`, or undefined when it is absent.
fn argument_at(args: &[Value], index: usize) -> Value {
    args.get(index).copied().unwrap_or(Value::UNDEFINED)
}

/// The time of day in nanoseconds since midnight.
fn time_of_day_nanos(time: [i32; PLAIN_TIME_FIELD_COUNT]) -> i128 {
    time.iter()
        .zip(TIME_UNIT_NANOSECOND_SCALES)
        .map(|(value, scale)| i128::from(*value) * scale)
        .sum::<i128>()
}

/// The time-of-day fields of nanoseconds since midnight, from the largest unit down.
fn plain_time_fields_from_nanoseconds(nanoseconds: i128) -> [i32; PLAIN_TIME_FIELD_COUNT] {
    let mut time = [0_i32; PLAIN_TIME_FIELD_COUNT];
    let mut remainder = nanoseconds;
    for (index, scale) in TIME_UNIT_NANOSECOND_SCALES.into_iter().enumerate() {
        time[index] = (remainder / scale) as i32;
        remainder %= scale;
    }
    time
}
