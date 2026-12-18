use quench_temporal::Arithmetic;
use crate::intl_prelude::*;
use crate::temporal_difference_options::DEFAULT_ROUND_MODE;
use crate::temporal_date_arithmetic::{
    DURATION_DAYS_FIELD, NANOS_PER_DAY, duration_nanos_from, join_time_nanos, split_time_nanos,
};

mod difference;
mod install;
mod string;
mod with;

pub(crate) use self::difference::TemporalPlainTimeDifferenceVm;
use self::install::TemporalPlainTimeInstallVm;
pub(crate) use self::string::TemporalPlainTimeStringVm;
pub(crate) use self::with::TemporalPlainTimeWithVm;

const PLAIN_TIME_FIELDS: [quench_runtime::bytecode::Atom; 6] = [
    quench_runtime::static_atom!("hour"),
    quench_runtime::static_atom!("minute"),
    quench_runtime::static_atom!("second"),
    quench_runtime::static_atom!("millisecond"),
    quench_runtime::static_atom!("microsecond"),
    quench_runtime::static_atom!("nanosecond"),
];
const PLAIN_TIME_FIELD_COUNT: usize = 6;
const DEFAULT_DIFFERENCE_LARGEST_UNIT: &str = "hour";
const DEFAULT_DIFFERENCE_SMALLEST_UNIT: &str = "nanosecond";
const PLAIN_TIME_FRACTIONAL_SECOND_DIGITS: usize = 9;
const PLAIN_TIME_TIME_COMPONENT_WIDTH: usize = 2;
const PLAIN_TIME_MINIMUM: i32 = 0;
const PLAIN_TIME_HOUR_LIMIT: i32 = 23;
const PLAIN_TIME_MINUTE_SECOND_LIMIT: i32 = 59;
const PLAIN_TIME_SUBSECOND_LIMIT: i32 = 999;
const PLAIN_TIME_WITH_FIELDS: [(quench_runtime::bytecode::Atom, i32); 6] = [
    (quench_runtime::static_atom!("hour"), PLAIN_TIME_HOUR_LIMIT),
    (quench_runtime::static_atom!("microsecond"), PLAIN_TIME_SUBSECOND_LIMIT),
    (quench_runtime::static_atom!("millisecond"), PLAIN_TIME_SUBSECOND_LIMIT),
    (quench_runtime::static_atom!("minute"), PLAIN_TIME_MINUTE_SECOND_LIMIT),
    (quench_runtime::static_atom!("nanosecond"), PLAIN_TIME_SUBSECOND_LIMIT),
    (quench_runtime::static_atom!("second"), PLAIN_TIME_MINUTE_SECOND_LIMIT),
];
const DECIMAL_BASE: i128 = 10;
pub(crate) const MINUTES_PER_HOUR: i128 = 60;
pub(crate) const SECONDS_PER_MINUTE: i128 = 60;
const HOUR_UNIT: usize = 1;
const MINUTE_UNIT: usize = 2;
const SECOND_UNIT: usize = 3;

#[quench_macros::ext(TemporalPlainTimeVm)]
impl Vm {
    pub(super) fn install_temporal_plain_time(
        &mut self,
        p: &ResidualProgram,
        temporal: Value,
    ) -> Result<(), JsError> {
        let constructor =
            self.native_in(Native::TemporalPlainTime, temporal, Some(self.realm.globals));
        self.set_builtin_function_name(constructor, quench_runtime::static_atom!("PlainTime"))?;
        let prototype = self.object();
        self.proto.temporal_plain_time = prototype;
        self.link_frozen_constructor(constructor, prototype)?;
        self.set_builtin_named(p, constructor, quench_runtime::static_atom!("compare"), Native::TemporalPlainTimeCompare)?;
        self.set_builtin_named(p, constructor, quench_runtime::static_atom!("from"), Native::TemporalPlainTimeFrom)?;
        self.install_plain_time_methods(p, prototype)?;
        self.install_plain_time_getters(prototype)?;
        self.set_builtin_named(p, prototype, quench_runtime::static_atom!("valueOf"), Native::TemporalPlainTimeValueOf)?;
        self.install_temporal_to_string_tag(prototype, "PlainTime")?;
        self.set_builtin_value_named(temporal, quench_runtime::static_atom!("PlainTime"), constructor)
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
        self.temporal_plain_time_object(p, time)
    }

    /// The receiver's PlainTime brand, or the error for a receiver without it.
    pub(super) fn temporal_plain_time_brand(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<(), JsError> {
        if !self.temporal_plain_time_has_brand(this) {
            return Err(self.type_error(p, "Not a PlainTime".into()));
        }
        Ok(())
    }

    /// The clock record of a PlainTime, after its brand check.
    pub(super) fn temporal_plain_time_clock(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<[i32; PLAIN_TIME_FIELD_COUNT], JsError> {
        self.temporal_plain_time_brand(p, this)?;
        crate::temporal_plain_date_time_conversion::to_time(self, p, this)
    }

    pub(super) fn temporal_plain_time_compare(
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

    /// PlainTime.prototype.add (or subtract): moves the time of day by a duration, wrapping at midnight.
    pub(super) fn temporal_plain_time_add(
        &mut self,
        p: &ResidualProgram,
        operation: Arithmetic,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let duration = self.duration_record(p, argument_at(args, 0))?;
        self.validate_duration_fields(p, &duration)?;
        let direction = operation.sign();
        let duration_nanoseconds = duration_nanos_from(&duration, DURATION_DAYS_FIELD);
        let time = crate::temporal_plain_date_time_conversion::to_time(self, p, this)?;
        let total =
            (join_time_nanos(time) + duration_nanoseconds * direction).rem_euclid(NANOS_PER_DAY);
        self.temporal_plain_time_object(p, split_time_nanos(total).map(|value| value as i32))
    }

    pub(super) fn temporal_plain_time_equals(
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

    pub(super) fn temporal_plain_time_round(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let parsed = crate::temporal_instant_round::read_options(self, p, argument_at(args, 0))?;
        let (unit, scale) = crate::temporal_instant_round::parse_unit(
            self,
            p,
            parsed.smallest_unit.as_deref(),
            crate::temporal_instant_round::RoundingDomain::PlainTime,
        )?;
        let increment = crate::temporal_instant_round::validate_increment(
            self,
            p,
            parsed.increment,
            (unit, scale),
            crate::temporal_instant_round::RoundingDomain::PlainTime,
        )?;
        let mode = parsed.rounding_mode.unwrap_or(DEFAULT_ROUND_MODE);
        let time = crate::temporal_plain_date_time_conversion::to_time(self, p, this)?;
        let quantum = scale * increment;
        let rounded =
            (quench_temporal::round_temporal_nanoseconds(join_time_nanos(time), quantum, mode)
                * quantum)
                .rem_euclid(NANOS_PER_DAY);
        self.temporal_plain_time_object(p, split_time_nanos(rounded).map(|value| value as i32))
    }

    /// PlainTime.from: a PlainTime from a time string, a PlainTime, or a property bag.
    pub(super) fn temporal_plain_time_from(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = argument_at(args, 0);
        if value.is_undefined() {
            return Err(self.type_error(p, "Invalid time".into()));
        }
        let time = crate::temporal_plain_date_time_conversion::to_time_with_options(
            self,
            p,
            value,
            argument_at(args, 1),
        )?;
        self.temporal_plain_time_object(p, time)
    }

    pub(super) fn temporal_plain_time_object(
        &mut self,
        p: &ResidualProgram,
        time: [i32; PLAIN_TIME_FIELD_COUNT],
    ) -> Result<Value, JsError> {
        let prototype = self.temporal_prototype(p, TemporalPrototype::PlainTime)?;
        let object = self.allocate_object(Self::empty_object(prototype));
        for (name, value) in PLAIN_TIME_FIELDS.into_iter().zip(time) {
            self.set_property(object, name, Value::number(f64::from(value)))?;
        }
        Ok(object)
    }

    fn temporal_plain_time_has_brand(&self, value: Value) -> bool {
        let Some(object) = self.object_data(value) else {
            return false;
        };
        let mut prototype = object.proto();
        while !prototype.is_null() {
            if self.is_temporal_prototype(prototype, TemporalPrototype::PlainTime) {
                return true;
            }
            let Some(object) = self.object_data(prototype) else {
                return false;
            };
            prototype = object.proto();
        }
        false
    }
}

/// The argument at `index`, or undefined when it is absent.
fn argument_at(args: &[Value], index: usize) -> Value {
    args.get(index).copied().unwrap_or(Value::UNDEFINED)
}

