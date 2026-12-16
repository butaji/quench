use crate::intl_prelude::*;
use crate::temporal_date_arithmetic::{
    DURATION_DAYS_FIELD, DURATION_HOURS_FIELD, DURATION_MONTHS_FIELD, DURATION_WEEKS_FIELD,
    DURATION_YEARS_FIELD, TIME_NANOSECOND_SCALES, balance_time, duration_nanos_from,
    round_then_balance,
};
use crate::temporal_instant_difference::TEMPORAL_DURATION_FIELDS;
use crate::temporal_difference_options::DEFAULT_ROUND_MODE;
use crate::temporal_instant_format::{DECIMAL_RADIX, MAX_FRACTIONAL_SECOND_DIGITS};
use quench_temporal::{OptionEnum, RoundingMode, TemporalUnit};
use quench_runtime::units::NANOSECONDS_PER_SECOND;

pub(crate) mod bag_fields;
pub(crate) mod calendar_getters;
mod format;
pub(crate) mod native;
mod relative;
mod round;
mod round_relative;
mod round_zoned;
mod total;
mod units;
use format::*;
use relative::{TemporalRelativeDate, TemporalRelativeVm, day_field_duration};
use round::TemporalDurationRoundVm;
use round_relative::TemporalDurationRoundRelativeVm;
use round_zoned::TemporalDurationRoundZonedVm;
use total::TemporalDurationTotalVm;
use units::*;

/// The six wall-clock fields shared by `PlainTime`, `PlainDateTime`, and `ZonedDateTime`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClockField {
    Hour,
    Minute,
    Second,
    Millisecond,
    Microsecond,
    Nanosecond,
}

impl ClockField {
    pub(crate) const COUNT: usize = 6;

    /// Extracts this field from a `[hour, minute, second, millisecond, microsecond, nanosecond]` array.
    pub(crate) const fn read<T: Copy>(self, fields: [T; Self::COUNT]) -> T {
        fields[self as usize]
    }
}

#[quench_macros::ext(ClockGettersVm)]
impl Vm {
    /// The wall-clock field `field` of a receiver, read from the clock record that `clock` takes from it.
    pub(crate) fn clock_field<T: Copy + Into<f64>>(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        field: ClockField,
        clock: fn(&mut Vm, &ResidualProgram, Value) -> Result<[T; ClockField::COUNT], JsError>,
    ) -> Result<Value, JsError> {
        let record = clock(self, p, this)?;
        Ok(Value::number(field.read(record).into()))
    }
}

const DURATION_MINUTES_FIELD: usize = 5;
const DURATION_SECONDS_FIELD: usize = 6;
const DURATION_MILLISECONDS_FIELD: usize = 7;
const DURATION_MICROSECONDS_FIELD: usize = 8;
const DURATION_NANOSECONDS_FIELD: usize = 9;
const DURATION_FIELD_READ_ORDER: [usize; TEMPORAL_DURATION_FIELDS] = [3, 4, 8, 7, 5, 1, 9, 6, 2, 0];
pub(crate) const DURATION_FIELDS: [&str; TEMPORAL_DURATION_FIELDS] = [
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

pub(crate) mod now;
use now::TemporalNowVm;

/// Installs one lazy Temporal group: the constructors it defines on the namespace.
type TemporalGroupInstall = fn(&mut Vm, &ResidualProgram, Value) -> Result<(), JsError>;

/// The Temporal namespace's lazy groups in key order, each with the names it defines. `Now` is
/// defined eagerly between the first and second groups.
const TEMPORAL_GROUPS: [(&[&str], TemporalGroupInstall); 7] = [
    (&["Duration"], |vm, p, temporal| {
        vm.install_temporal_duration(p, temporal)
    }),
    (&["PlainTime"], |vm, p, temporal| {
        vm.install_temporal_plain_time(p, temporal)
    }),
    (&["PlainDate"], |vm, p, temporal| {
        vm.install_temporal_plain_date(p, temporal)
    }),
    (&["PlainMonthDay", "PlainYearMonth"], |vm, p, temporal| {
        vm.install_temporal_calendar_projections(p, temporal)
    }),
    (&["PlainDateTime"], |vm, p, temporal| {
        vm.install_temporal_plain_date_time(p, temporal)
    }),
    (&["Instant"], |vm, p, temporal| {
        vm.install_temporal_instant(p, temporal)
    }),
    (&["ZonedDateTime"], |vm, p, temporal| {
        vm.install_temporal_zoned_date_time(p, temporal)
    }),
];

/// The Temporal prototypes natives build objects from. Each is set by its group's installer.
#[derive(Clone, Copy)]
pub(crate) enum TemporalPrototype {
    PlainDate,
    PlainTime,
    PlainMonthDay,
    PlainYearMonth,
}

/// The `TEMPORAL_GROUPS` entry that defines each `TemporalPrototype`, in declaration order.
const TEMPORAL_PROTOTYPE_GROUPS: [usize; 4] = [2, 1, 3, 3];

#[quench_macros::ext(TemporalVm)]
impl Vm {
    /// The layer's `Temporal` initializer. The namespace's own initializer (no environment) builds
    /// the namespace and binds it; a group's initializer installs that group alone.
    pub(super) fn install_temporal(&mut self, p: &ResidualProgram) -> Result<(), JsError> {
        let Some(env) = self.active_native_env() else {
            let temporal = self.build_temporal_namespace(p)?;
            let global = self.realm.globals;
            return self.set_builtin_value_named(global, "Temporal", temporal);
        };
        let (temporal, index) = self.namespace_group_of_env(p, env)?;
        let (_, install) = TEMPORAL_GROUPS[index];
        install(self, p, temporal)
    }

    /// The Temporal namespace with one lazy group per constructor group and `Now`, not bound to
    /// `Temporal` on the global.
    fn build_temporal_namespace(&mut self, p: &ResidualProgram) -> Result<Value, JsError> {
        let temporal = self.object();
        self.define_namespace_group(
            p,
            temporal,
            Native::TemporalInitialize,
            0,
            TEMPORAL_GROUPS[0].0,
        )?;
        self.install_builtin_to_string_tag(temporal, "Temporal")?;
        self.install_temporal_now(p, temporal)?;
        for (index, (names, _)) in TEMPORAL_GROUPS.into_iter().enumerate().skip(1) {
            self.define_namespace_group(p, temporal, Native::TemporalInitialize, index, names)?;
        }
        Ok(temporal)
    }

    fn install_temporal_duration(
        &mut self,
        p: &ResidualProgram,
        temporal: Value,
    ) -> Result<(), JsError> {
        let duration =
            self.native_in(Native::TemporalDuration, temporal, Some(self.realm.globals));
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
        self.set_builtin_value_named(temporal, "Duration", duration)
    }

    /// The current value of `kind`'s prototype, `NULL` while its group is not built.
    pub(crate) fn temporal_prototype_slot(&self, kind: TemporalPrototype) -> Value {
        match kind {
            TemporalPrototype::PlainDate => self.proto.temporal_plain_date,
            TemporalPrototype::PlainTime => self.proto.temporal_plain_time,
            TemporalPrototype::PlainMonthDay => self.proto.temporal_plain_month_day,
            TemporalPrototype::PlainYearMonth => self.proto.temporal_plain_year_month,
        }
    }

    /// `kind`'s prototype, its group built first when it is not built yet.
    pub(crate) fn temporal_prototype(
        &mut self,
        p: &ResidualProgram,
        kind: TemporalPrototype,
    ) -> Result<Value, JsError> {
        let group = TEMPORAL_PROTOTYPE_GROUPS[kind as usize];
        self.materialize_namespace_member(
            p,
            "Temporal",
            TEMPORAL_GROUPS[group].0[0],
            |vm| !vm.temporal_prototype_slot(kind).is_null(),
            |vm| vm.build_temporal_namespace(p),
        )?;
        Ok(self.temporal_prototype_slot(kind))
    }

    /// Whether `proto` is `kind`'s prototype. An unbuilt prototype matches no object.
    pub(crate) fn is_temporal_prototype(&self, proto: Value, kind: TemporalPrototype) -> bool {
        let slot = self.temporal_prototype_slot(kind);
        !slot.is_null() && proto == slot
    }

    /// Installs `name` on `prototype` as an accessor property whose getter is `native`, named
    /// `get name`.
    pub(crate) fn install_getter(
        &mut self,
        prototype: Value,
        name: &str,
        native: Native,
    ) -> Result<(), JsError> {
        let getter = self.native_value(native);
        self.set_builtin_function_name(getter, &format!("get {name}"))?;
        let atom = self.intern_atom(name);
        self.set_property_with_attributes(
            prototype,
            atom,
            Value::UNDEFINED,
            PropertyAttributes::builtin_accessor(Some(getter), None),
        )?;
        Ok(())
    }

    fn install_duration_getters(&mut self, prototype: Value) -> Result<(), JsError> {
        let getters = DURATION_FIELDS.into_iter().zip(DURATION_GETTERS).chain([
            ("sign", Native::TemporalDurationSignGetter),
            ("blank", Native::TemporalDurationBlankGetter),
        ]);
        for (name, native) in getters {
            self.install_getter(prototype, name, native)?;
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
            PropertyAttributes::FROZEN,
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
            object: Box::new(Self::empty_object(self.proto.object)),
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

    /// `globalThis.Temporal[name]`, read at the call: an intrinsic constructor or namespace member.
    pub(crate) fn temporal_intrinsic(
        &mut self,
        p: &ResidualProgram,
        name: &str,
    ) -> Result<Value, JsError> {
        let temporal_atom = self.intern_atom("Temporal");
        let temporal = self.get_property(p, self.realm.globals, temporal_atom)?;
        let name_atom = self.intern_atom(name);
        self.get_property(p, temporal, name_atom)
    }

    pub(super) fn make_temporal_duration(
        &mut self,
        p: &ResidualProgram,
        fields: [f64; TEMPORAL_DURATION_FIELDS],
    ) -> Result<Value, JsError> {
        let constructor = self.temporal_intrinsic(p, "Duration")?;
        let prototype_atom = self.prototype_atom();
        let prototype = self.get_property(p, constructor, prototype_atom)?;
        let value = self.allocate_cell(Cell::TemporalDuration {
            object: Box::new(Self::empty_object(prototype)),
            fields: Box::new(fields),
        });
        Ok(value)
    }
}
