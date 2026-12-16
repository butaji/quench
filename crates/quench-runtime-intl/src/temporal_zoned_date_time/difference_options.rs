use quench_temporal::DifferenceDirection;
use super::*;
use crate::option_read::{get_option, read_string_option};
use crate::temporal_date_arithmetic::{
    DURATION_HOURS_FIELD, TIME_NANOSECOND_SCALES, round_then_balance,
};

#[quench_macros::ext(TemporalZonedDateTimeDifferenceOptionsVm)]
impl Vm {
    fn temporal_zoned_date_time_difference_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<DifferenceOptions, JsError> {
        if !options.is_undefined() && !self.is_object_like(options) {
            return Err(self.type_error(p, "Invalid options".into()));
        }
        let largest_value = self.difference_option_string(p, options, "largestUnit")?;
        let increment = self.read_zoned_difference_increment(p, options)?;
        let rounding_mode = if options.is_undefined() {
            DEFAULT_ROUNDING_MODE
        } else {
            get_option(self, p, options, "roundingMode")?.unwrap_or(DEFAULT_ROUNDING_MODE)
        };
        let smallest_value = self
            .difference_option_string(p, options, "smallestUnit")?
            .unwrap_or_else(|| "nanosecond".to_owned());
        let smallest = canonical_zoned_difference_unit(&smallest_value)
            .ok_or_else(|| self.range_error(p, "Invalid smallestUnit".into()))?;
        let largest_value = largest_value.unwrap_or_else(|| default_largest_unit(smallest));
        let largest = if normalize_zoned_difference_unit(&largest_value) == "auto" {
            "hour"
        } else {
            canonical_zoned_difference_unit(&largest_value)
                .ok_or_else(|| self.range_error(p, "Invalid largestUnit".into()))?
        };
        self.validate_difference_options(p, (smallest, largest), increment)?;
        Ok(DifferenceOptions {
            largest,
            smallest,
            increment,
            rounding_mode,
        })
    }

    /// Checks the unit order, rounding mode, and increment of resolved difference options.
    fn validate_difference_options(
        &mut self,
        p: &ResidualProgram,
        (smallest, largest): (&str, &str),
        increment: i128,
    ) -> Result<(), JsError> {
        if zoned_date_time_unit_rank(smallest) < zoned_date_time_unit_rank(largest) {
            return Err(self.range_error(p, "smallestUnit larger than largestUnit".into()));
        }
        if !crate::temporal_date_time_difference::difference_increment_is_valid(
            increment as f64,
            smallest,
            crate::temporal_date_time_difference::DifferenceDomain::ZonedDateTime,
        ) {
            return Err(self.range_error(p, "Invalid roundingIncrement".into()));
        }
        Ok(())
    }

    /// The raw value of a difference option, undefined when the options object is undefined.
    fn difference_option_value(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        name: &str,
    ) -> Result<Value, JsError> {
        if options.is_undefined() {
            Ok(Value::UNDEFINED)
        } else {
            read_option(self, p, options, name)
        }
    }

    /// A string difference option, or `None` when it is undefined.
    fn difference_option_string(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        name: &str,
    ) -> Result<Option<String>, JsError> {
        if options.is_undefined() {
            return Ok(None);
        }
        read_string_option(self, p, options, name)
    }

    /// The roundingIncrement difference option, truncated and bounded to the calendar limit.
    fn read_zoned_difference_increment(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<i128, JsError> {
        let increment_value = self.difference_option_value(p, options, "roundingIncrement")?;
        if increment_value.is_undefined() {
            return Ok(MIN_ROUNDING_INCREMENT);
        }
        let increment = self.to_number(p, increment_value)?;
        if !increment.is_finite()
            || increment <= 0.0
            || increment
                > crate::temporal_date_time_difference::MAX_CALENDAR_DIFFERENCE_ROUNDING_INCREMENT
                    as f64
        {
            return Err(self.range_error(p, "Invalid roundingIncrement".into()));
        }
        Ok(increment.trunc() as i128)
    }

    fn zoned_date_time_local_plain_date_time(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        value: &ZonedDateTimeRecord,
    ) -> Result<Value, JsError> {
        let fields = zoned_date_time_fields(value.epoch_nanoseconds, &value.time_zone)
            .ok_or_else(|| self.range_error(p, "Invalid epochNanoseconds".into()))?;
        let args = [
            Value::number(f64::from(fields[ZONED_FIELD_YEAR])),
            Value::number(f64::from(fields[ZONED_FIELD_MONTH])),
            Value::number(f64::from(fields[ZONED_FIELD_DAY])),
            Value::number(f64::from(fields[ZONED_FIELD_HOUR])),
            Value::number(f64::from(fields[ZONED_FIELD_MINUTE])),
            Value::number(f64::from(fields[ZONED_FIELD_SECOND])),
            Value::number(f64::from(fields[ZONED_FIELD_MILLISECOND])),
            Value::number(f64::from(fields[ZONED_FIELD_MICROSECOND])),
            Value::number(f64::from(fields[ZONED_FIELD_NANOSECOND])),
            self.allocate_string(value.calendar.name().into()),
        ];
        self.temporal_plain_date_time_construct(p, &args, constructor)
    }

    fn zoned_date_time_time_difference(
        &mut self,
        p: &ResidualProgram,
        direction: DifferenceDirection,
        left: &ZonedDateTimeRecord,
        right: &ZonedDateTimeRecord,
        options: &DifferenceOptions,
    ) -> Result<Value, JsError> {
        let difference = (right.epoch_nanoseconds - left.epoch_nanoseconds) * direction.sign();
        let quantum = zoned_date_time_unit_nanoseconds(options.smallest)
            .ok_or_else(|| self.range_error(p, "Invalid smallestUnit".into()))?
            * options.increment;
        let first = zoned_date_time_unit_rank(options.largest)
            .saturating_sub(zoned_date_time_unit_rank("hour"))
            + 1;
        let balanced = round_then_balance(
            difference,
            quantum,
            options.rounding_mode,
            first,
            TIME_NANOSECOND_SCALES.len() - 1,
        );
        let mut fields = [0.0; TEMPORAL_DURATION_FIELDS];
        for (slot, value) in fields[DURATION_HOURS_FIELD..].iter_mut().zip(&balanced[1..]) {
            *slot = *value as f64;
        }
        self.make_temporal_duration(p, fields)
    }
}

/// The default largestUnit of a difference: the smallestUnit when it is finer than an hour,
/// otherwise an hour.
fn default_largest_unit(smallest: &str) -> String {
    if zoned_date_time_unit_rank(smallest) < zoned_date_time_unit_rank("hour") {
        smallest.to_owned()
    } else {
        "hour".to_owned()
    }
}

