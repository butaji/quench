use crate::dispatch::temporal::InstantNative;
use crate::intl_prelude::*;
use crate::temporal_date_projection::TemporalDateProjectionVm;
use quench_temporal::Arithmetic;
mod install;
use install::TemporalInstantInstallVm;
use quench_runtime::units::NANOSECONDS_PER_MILLISECOND;
const MAX_INSTANT_EPOCH_NANOSECONDS: i128 = 8_640_000_000_000_000_000_000;
pub(super) const INSTANT_NANOSECONDS_PER_SECOND: i128 = 1_000_000_000;
const INSTANT_NANOSECONDS_PER_MICROSECOND: i128 = 1_000;
const INSTANT_SECONDS_PER_MINUTE: i128 = 60;
const INSTANT_MINUTES_PER_HOUR: i128 = 60;
const INSTANT_HOURS_PER_DAY: i128 = 24;
const INSTANT_NANOSECONDS_PER_MINUTE: i128 =
    INSTANT_SECONDS_PER_MINUTE * INSTANT_NANOSECONDS_PER_SECOND;
const INSTANT_NANOSECONDS_PER_HOUR: i128 =
    INSTANT_MINUTES_PER_HOUR * INSTANT_NANOSECONDS_PER_MINUTE;
const INSTANT_NANOSECONDS_PER_DAY: i128 = INSTANT_HOURS_PER_DAY * INSTANT_NANOSECONDS_PER_HOUR;
const INSTANT_DURATION_UNIT_SCALES: [i128; 7] = [
    INSTANT_NANOSECONDS_PER_DAY,
    INSTANT_NANOSECONDS_PER_HOUR,
    INSTANT_NANOSECONDS_PER_MINUTE,
    INSTANT_NANOSECONDS_PER_SECOND,
    NANOSECONDS_PER_MILLISECOND,
    INSTANT_NANOSECONDS_PER_MICROSECOND,
    1,
];
/// Field indices of a duration record: the day unit starts the time-scaled units, the hour
/// unit ends the date units.
const DURATION_DAY_FIELD: usize = 3;
const DURATION_HOUR_FIELD: usize = 4;
/// Field indices and count of a zoned date-time's field list.
pub(crate) const ZONED_FIELD_COUNT: usize = 9;
const ZONED_YEAR_FIELD: usize = 0;
const ZONED_MONTH_FIELD: usize = 1;
const ZONED_DAY_FIELD: usize = 2;
const ZONED_FIRST_TIME_FIELD: usize = 3;
const WALL_CLOCK_FIELD_COUNT: usize = 6;

#[quench_macros::ext(TemporalInstantVm)]
impl Vm {
    pub(super) fn install_temporal_instant(
        &mut self,
        p: &ResidualProgram,
        temporal: Value,
    ) -> Result<(), JsError> {
        let constructor =
            self.native_with_realm(Native::TemporalInstant, temporal, self.realm.globals);
        self.set_builtin_function_name(constructor, "Instant")?;
        let prototype = self.object();
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        self.lock_instant_constructor_prototype(constructor)?;
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.install_instant_statics(p, constructor)?;
        self.install_instant_accessors(prototype)?;
        self.install_instant_methods(p, prototype)?;
        self.install_instant_to_string_tag(prototype)?;
        self.set_builtin_value_named(temporal, "Instant", constructor)
    }

    pub(super) fn temporal_instant_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let bigint = self.to_bigint(p, value)?;
        let epoch = i128::try_from(bigint)
            .map_err(|_| self.range_error(p, "epochNanoseconds outside supported range".into()))?;
        if epoch.unsigned_abs() > MAX_INSTANT_EPOCH_NANOSECONDS as u128 {
            return Err(self.range_error(p, "epochNanoseconds outside supported range".into()));
        }
        let prototype = self.constructor_prototype(p, new_target, self.proto.object)?;
        Ok(self.allocate_cell(Cell::TemporalInstant {
            object: Box::new(Self::empty_object(prototype)),
            epoch_nanoseconds: Box::new(epoch),
        }))
    }

    pub(super) fn temporal_instant_native(
        &mut self,
        p: &ResidualProgram,
        call: InstantNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            InstantNative::TemporalInstant => {
                Err(self.type_error(p, "Temporal.Instant requires new".into()))
            }
            InstantNative::TemporalInstantFrom => {
                self.temporal_instant_from(p, args.first().copied().unwrap_or(Value::UNDEFINED))
            }
            InstantNative::TemporalInstantFromEpochNanoseconds => {
                self.temporal_instant_from_epoch_nanoseconds(p, args)
            }
            InstantNative::TemporalInstantFromEpochMilliseconds => {
                self.temporal_instant_from_epoch_milliseconds(p, args)
            }
            InstantNative::TemporalInstantCompare => self.temporal_instant_compare(p, args),
            InstantNative::TemporalInstantEpochNanosecondsGetter => {
                self.temporal_instant_epoch_nanoseconds_getter(p, this)
            }
            InstantNative::TemporalInstantEpochMillisecondsGetter => {
                self.temporal_instant_epoch_milliseconds_getter(p, this)
            }
            InstantNative::TemporalInstantToString => {
                self.temporal_instant_to_string(p, this, args)
            }
            _ => self.temporal_instant_methods(p, call, this, args),
        }
    }

    /// The Instant's JSON, value, equality and arithmetic methods, and its difference methods.
    fn temporal_instant_methods(
        &mut self,
        p: &ResidualProgram,
        call: InstantNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            InstantNative::TemporalInstantToJSON => self.temporal_instant_to_string(p, this, &[]),
            InstantNative::TemporalInstantValueOf => self.temporal_instant_value_of(p),
            InstantNative::TemporalInstantEquals => self.temporal_instant_equals(p, this, args),
            InstantNative::TemporalInstantAdd => {
                self.temporal_instant_arithmetic(p, this, args, Arithmetic::Add)
            }
            InstantNative::TemporalInstantSubtract => {
                self.temporal_instant_arithmetic(p, this, args, Arithmetic::Subtract)
            }
            InstantNative::TemporalInstantRound => {
                crate::temporal_instant_round::round(self, p, this, args)
            }
            _ => self.temporal_instant_difference_zoned(p, call, this, args),
        }
    }

    /// The Instant's differences, and its conversion to a zoned date-time.
    fn temporal_instant_difference_zoned(
        &mut self,
        p: &ResidualProgram,
        call: InstantNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            InstantNative::TemporalInstantSince => {
                crate::temporal_instant_difference::since(self, p, this, args)
            }
            InstantNative::TemporalInstantUntil => {
                crate::temporal_instant_difference::until(self, p, this, args)
            }
            InstantNative::TemporalInstantToZonedDateTimeISO => {
                let epoch = self.temporal_instant_epoch(p, this)?;
                let time_zone = args.first().copied().unwrap_or(Value::UNDEFINED);
                self.temporal_instant_to_zoned_date_time_iso(p, epoch, time_zone)
            }
            _ => unreachable!("the Instant routes before this one route their natives"),
        }
    }

    fn temporal_instant_from(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Value, JsError> {
        let epoch = self.temporal_instant_input(p, value)?;
        let constructor = self.temporal_instant_constructor(p)?;
        self.make_temporal_instant(p, epoch, constructor)
    }

    fn temporal_instant_from_epoch_nanoseconds(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let epoch = i128::try_from(self.to_bigint(p, value)?).map_err(|_| {
            self.range_error(p, "epochNanoseconds outside supported range".into())
        })?;
        let constructor = self.temporal_instant_constructor(p)?;
        self.make_temporal_instant(p, epoch, constructor)
    }

    fn temporal_instant_from_epoch_milliseconds(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let milliseconds = self.to_number(p, value)?;
        let limit = (MAX_INSTANT_EPOCH_NANOSECONDS / NANOSECONDS_PER_MILLISECOND) as f64;
        if !milliseconds.is_finite() || milliseconds.fract() != 0.0 || milliseconds.abs() > limit
        {
            return Err(self.range_error(p, "Invalid epochMilliseconds".into()));
        }
        let epoch = (milliseconds as i128) * NANOSECONDS_PER_MILLISECOND;
        let constructor = self.temporal_instant_constructor(p)?;
        self.make_temporal_instant(p, epoch, constructor)
    }

    fn temporal_instant_compare(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let left =
            self.temporal_instant_input(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let right =
            self.temporal_instant_input(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
        let order = f64::from(left.cmp(&right) as i8);
        Ok(Value::number(order))
    }

    fn temporal_instant_epoch_nanoseconds_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let epoch = self.temporal_instant_epoch(p, this)?;
        Ok(self.allocate_cell(Cell::bigint(epoch.into())))
    }

    fn temporal_instant_epoch_milliseconds_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let epoch = self.temporal_instant_epoch(p, this)?;
        Ok(Value::number(
            epoch.div_euclid(NANOSECONDS_PER_MILLISECOND) as f64,
        ))
    }

    fn temporal_instant_to_string(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let epoch = self.temporal_instant_epoch(p, this)?;
        let options = crate::temporal_instant_format::read_options(
            self,
            p,
            args.first().copied().unwrap_or(Value::UNDEFINED),
            false,
        )?;
        let text = match options.time_zone.as_deref() {
            Some(time_zone) => self.zoned_instant_text(p, epoch, time_zone, &options)?,
            None => {
                crate::temporal_instant_format::format_temporal_datetime(epoch, &options, None, "Z")
            }
        }
        .ok_or_else(|| self.range_error(p, "Invalid epochNanoseconds".into()))?;
        Ok(self.allocate_string(text.into()))
    }

    fn zoned_instant_text(
        &mut self,
        p: &ResidualProgram,
        epoch: i128,
        time_zone: &str,
        options: &crate::temporal_instant_format::TemporalStringOptions,
    ) -> Result<Option<String>, JsError> {
        let fields = crate::temporal_zoned_date_time::zoned_date_time_fields(epoch, time_zone)
            .ok_or_else(|| self.range_error(p, "Invalid epochNanoseconds".into()))?;
        let (date, time) = zoned_date_and_time(fields);
        let local = crate::temporal_zoned_date_time::local_epoch_from_iso_fields(date, time);
        let offset = crate::temporal_zoned_date_time::timezone_offset_nanoseconds(time_zone, epoch)
            .ok_or_else(|| self.range_error(p, "Invalid time zone".into()))?;
        let offset_text = crate::temporal_zoned_date_time::format_offset_nanoseconds(
            crate::temporal_zoned_date_time::time_zone_display_offset(time_zone, offset),
        );
        Ok(crate::temporal_instant_format::format_temporal_datetime(
            local,
            options,
            None,
            &offset_text,
        ))
    }

    fn temporal_instant_value_of(&mut self, p: &ResidualProgram) -> Result<Value, JsError> {
        Err(self.type_error(
            p,
            "Temporal.Instant.prototype.valueOf is not allowed".into(),
        ))
    }

    fn temporal_instant_equals(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let epoch = self.temporal_instant_epoch(p, this)?;
        let other =
            self.temporal_instant_input(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        Ok(if epoch == other {
            Value::TRUE
        } else {
            Value::FALSE
        })
    }

    fn temporal_instant_arithmetic(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        operation: Arithmetic,
    ) -> Result<Value, JsError> {
        let epoch = self.temporal_instant_epoch(p, this)?;
        let input = args.first().copied().unwrap_or(Value::UNDEFINED);
        let duration = self.temporal_instant_duration_nanoseconds(p, input)?;
        let delta = match operation {
            Arithmetic::Add => Some(duration),
            Arithmetic::Subtract => duration.checked_neg(),
        }
        .ok_or_else(|| self.range_error(p, "Instant duration is outside supported range".into()))?;
        let epoch = epoch
            .checked_add(delta)
            .ok_or_else(|| self.range_error(p, "Instant is outside supported range".into()))?;
        let constructor = self.temporal_instant_constructor(p)?;
        self.make_temporal_instant(p, epoch, constructor)
    }

    pub(super) fn make_temporal_instant(
        &mut self,
        p: &ResidualProgram,
        epoch: i128,
        new_target: Value,
    ) -> Result<Value, JsError> {
        if epoch.unsigned_abs() > MAX_INSTANT_EPOCH_NANOSECONDS as u128 {
            return Err(self.range_error(p, "epochNanoseconds outside supported range".into()));
        }
        let prototype = self.constructor_prototype(p, new_target, self.proto.object)?;
        Ok(self.allocate_cell(Cell::TemporalInstant {
            object: Box::new(Self::empty_object(prototype)),
            epoch_nanoseconds: Box::new(epoch),
        }))
    }

    pub(super) fn temporal_instant_epoch(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<i128, JsError> {
        match self.heap_reads().get(value) {
            Some(Cell::TemporalInstant {
                epoch_nanoseconds, ..
            }) => Ok(**epoch_nanoseconds),
            _ => Err(self.type_error(
                p,
                "Temporal.Instant method called on incompatible receiver".into(),
            )),
        }
    }

    pub(super) fn temporal_instant_constructor(
        &mut self,
        p: &ResidualProgram,
    ) -> Result<Value, JsError> {
        let temporal_atom = self.intern_atom("Temporal");
        let temporal = self.get_property(p, self.realm.globals, temporal_atom)?;
        let instant_atom = self.intern_atom("Instant");
        self.get_property(p, temporal, instant_atom)
    }

    pub(super) fn temporal_instant_input(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<i128, JsError> {
        if let Some(Cell::TemporalInstant {
            epoch_nanoseconds, ..
        }) = self.heap_reads().get(value)
        {
            return Ok(**epoch_nanoseconds);
        }
        if let Some(Cell::TemporalZonedDateTime { instant, .. }) = self.heap_reads().get(value) {
            return Ok(instant.epoch_nanoseconds);
        }
        if value.is_null() || value.is_undefined() {
            return Err(self.type_error(p, "Invalid Instant input".into()));
        }
        if !self.is_string(value) && !self.is_object_like(value) {
            return Err(self.type_error(p, "Invalid Instant input".into()));
        }
        let text = self.to_string(p, value)?;
        crate::temporal_plain_date_time_conversion::validate_annotations(self, p, &text)?;
        let Some(epoch) =
            crate::temporal_zoned_date_time::parse_iso_instant_epoch_nanoseconds(&text)
        else {
            return Err(self.range_error(p, "Invalid Instant string".into()));
        };
        if epoch.unsigned_abs() > MAX_INSTANT_EPOCH_NANOSECONDS as u128 {
            return Err(self.range_error(p, "Instant is outside supported range".into()));
        }
        Ok(epoch)
    }

    fn temporal_instant_duration_nanoseconds(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<i128, JsError> {
        let fields = self.duration_record(p, value)?;
        if fields[..DURATION_HOUR_FIELD]
            .iter()
            .any(|field| *field != 0.0)
        {
            return Err(self.range_error(p, "Instant arithmetic does not accept date units".into()));
        }
        if fields[DURATION_HOUR_FIELD..]
            .iter()
            .any(|field| !field.is_finite() || field.fract() != 0.0)
        {
            return Err(self.range_error(p, "Instant duration fields must be integral".into()));
        }
        let sign = fields
            .iter()
            .find(|field| **field != 0.0)
            .map_or(0.0, |field| field.signum());
        if fields
            .iter()
            .any(|field| *field != 0.0 && field.signum() != sign)
        {
            return Err(self.range_error(p, "Instant duration fields must share a sign".into()));
        }
        fields[DURATION_DAY_FIELD..]
            .iter()
            .zip(INSTANT_DURATION_UNIT_SCALES)
            .try_fold(0_i128, |total, (field, scale)| {
                let field = *field as i128;
                total.checked_add(field.checked_mul(scale)?)
            })
            .ok_or_else(|| {
                self.range_error(p, "Instant duration is outside supported range".into())
            })
    }
}

/// The ISO date and the wall-clock time (hour to nanosecond) of a zoned date-time's fields.
fn zoned_date_and_time(
    fields: [i32; ZONED_FIELD_COUNT],
) -> (crate::temporal_date::IsoDate, [u32; WALL_CLOCK_FIELD_COUNT]) {
    let date = crate::temporal_date::IsoDate {
        year: fields[ZONED_YEAR_FIELD],
        month: fields[ZONED_MONTH_FIELD] as u32,
        day: fields[ZONED_DAY_FIELD] as u32,
    };
    let time = std::array::from_fn(|index| fields[ZONED_FIRST_TIME_FIELD + index] as u32);
    (date, time)
}
