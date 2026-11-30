use super::*;

#[quench_macros::ext(TemporalZonedDateTimeDifferenceOptionsVm)]
impl Vm {
    fn temporal_zoned_date_time_difference_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<ZonedDateTimeDifferenceOptions, JsError> {
        if !options.is_undefined() && !self.is_object_like(options) {
            return Err(self.type_error(p, "Invalid options".into()));
        }
        let largest_value = self.difference_option_string(p, options, "largestUnit")?;
        let increment = self.read_difference_increment(p, options)?;
        let rounding_mode = self
            .difference_option_string(p, options, "roundingMode")?
            .unwrap_or_else(|| "trunc".to_owned());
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
        self.validate_difference_options(p, (smallest, largest), &rounding_mode, increment)?;
        Ok(ZonedDateTimeDifferenceOptions {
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
        rounding_mode: &str,
        increment: i128,
    ) -> Result<(), JsError> {
        if zoned_date_time_unit_rank(smallest) < zoned_date_time_unit_rank(largest) {
            return Err(self.range_error(p, "smallestUnit larger than largestUnit".into()));
        }
        if !ROUNDING_MODES.contains(&rounding_mode) {
            return Err(self.range_error(p, "Invalid roundingMode".into()));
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
            self.get_option_property(p, options, name)
        }
    }

    /// A string difference option, or `None` when it is undefined.
    fn difference_option_string(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        name: &str,
    ) -> Result<Option<String>, JsError> {
        let value = self.difference_option_value(p, options, name)?;
        if value.is_undefined() {
            Ok(None)
        } else {
            Ok(Some(self.to_string(p, value)?))
        }
    }

    /// The roundingIncrement difference option, truncated and bounded to the calendar limit.
    fn read_difference_increment(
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
            self.allocate_string(value.calendar.clone().into()),
        ];
        self.temporal_plain_date_time_construct(p, &args, constructor)
    }

    fn zoned_date_time_time_difference(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        left: &ZonedDateTimeRecord,
        right: &ZonedDateTimeRecord,
        options: &ZonedDateTimeDifferenceOptions,
    ) -> Result<Value, JsError> {
        let direction = if native == Native::TemporalZonedDateTimeSince {
            -1_i128
        } else {
            1_i128
        };
        let difference = (right.epoch_nanoseconds - left.epoch_nanoseconds) * direction;
        let quantum = zoned_date_time_unit_nanoseconds(options.smallest)
            .ok_or_else(|| self.range_error(p, "Invalid smallestUnit".into()))?
            * options.increment;
        let rounded = quench_temporal::round_temporal_nanoseconds(
            difference,
            quantum,
            &options.rounding_mode,
        ) * quantum;
        let mut time = time_units_from_nanoseconds(rounded.unsigned_abs() as i128);
        let first_unit = zoned_date_time_unit_rank(options.largest)
            .saturating_sub(zoned_date_time_unit_rank("hour"));
        fold_largest_time_units(&mut time, first_unit);
        let fields = duration_fields_from_time(time, rounded.signum());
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

/// The hour, minute, second, and sub-second units of a nanosecond count, largest first.
fn time_units_from_nanoseconds(nanoseconds: i128) -> [i128; ZONED_TIME_FIELD_COUNT] {
    let mut time = [0_i128; ZONED_TIME_FIELD_COUNT];
    let mut remainder = nanoseconds;
    for (index, scale) in crate::temporal_date_arithmetic::TIME_UNIT_NANOSECOND_SCALES
        .into_iter()
        .enumerate()
    {
        time[index] = remainder / scale;
        remainder %= scale;
    }
    time
}

/// Folds the units smaller than the largest unit into that unit, so that the largest unit
/// carries the whole time and the smaller ones are zero.
fn fold_largest_time_units(time: &mut [i128; ZONED_TIME_FIELD_COUNT], first_unit: usize) {
    if first_unit == 0 {
        return;
    }
    let scales = crate::temporal_date_arithmetic::TIME_UNIT_NANOSECOND_SCALES;
    time[first_unit] += time[..first_unit]
        .iter()
        .zip(scales.iter().take(first_unit))
        .map(|(value, scale)| value * scale)
        .sum::<i128>()
        / scales[first_unit];
    time[..first_unit].fill(0);
}

/// The duration fields of signed time units, placed after the date fields.
fn duration_fields_from_time(
    time: [i128; ZONED_TIME_FIELD_COUNT],
    sign: i128,
) -> [f64; TEMPORAL_DURATION_FIELDS] {
    let mut fields = [0.0; TEMPORAL_DURATION_FIELDS];
    for (index, value) in time.into_iter().enumerate() {
        fields[index + crate::temporal_date_arithmetic::DURATION_HOURS_FIELD] =
            (value * sign) as f64;
    }
    fields
}
