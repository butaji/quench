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
        let largest_value = if options.is_undefined() {
            Value::UNDEFINED
        } else {
            self.get_option_property(p, options, "largestUnit")?
        };
        let largest_was_default = largest_value.is_undefined();
        let largest_value = if largest_was_default {
            None
        } else {
            Some(self.to_string(p, largest_value)?)
        };
        let increment_value = if options.is_undefined() {
            Value::UNDEFINED
        } else {
            self.get_option_property(p, options, "roundingIncrement")?
        };
        let increment = if increment_value.is_undefined() {
            MIN_ROUNDING_INCREMENT
        } else {
            let increment = self.to_number(p, increment_value)?;
            if !increment.is_finite()
                || increment <= 0.0
                || increment
                    > crate::temporal_date_time_difference::MAX_CALENDAR_DIFFERENCE_ROUNDING_INCREMENT
                        as f64
            {
                return Err(self.range_error(p, "Invalid roundingIncrement".into()));
            }
            increment.trunc() as i128
        };
        let mode_value = if options.is_undefined() {
            Value::UNDEFINED
        } else {
            self.get_option_property(p, options, "roundingMode")?
        };
        let rounding_mode = if mode_value.is_undefined() {
            "trunc".to_owned()
        } else {
            self.to_string(p, mode_value)?
        };
        let smallest_value = if options.is_undefined() {
            Value::UNDEFINED
        } else {
            self.get_option_property(p, options, "smallestUnit")?
        };
        let smallest_was_default = smallest_value.is_undefined();
        let smallest_value = if smallest_was_default {
            "nanosecond".to_owned()
        } else {
            self.to_string(p, smallest_value)?
        };
        let smallest = canonical_zoned_difference_unit(&smallest_value)
            .ok_or_else(|| self.range_error(p, "Invalid smallestUnit".into()))?;
        let largest_value = largest_value.unwrap_or_else(|| {
            if largest_was_default
                && zoned_date_time_unit_rank(smallest) < zoned_date_time_unit_rank("hour")
            {
                smallest.to_owned()
            } else {
                "hour".to_owned()
            }
        });
        let largest = if normalize_zoned_difference_unit(&largest_value) == "auto" {
            "hour"
        } else {
            canonical_zoned_difference_unit(&largest_value)
                .ok_or_else(|| self.range_error(p, "Invalid largestUnit".into()))?
        };
        if zoned_date_time_unit_rank(smallest) < zoned_date_time_unit_rank(largest) {
            return Err(self.range_error(p, "smallestUnit larger than largestUnit".into()));
        }
        if !ROUNDING_MODES.contains(&rounding_mode.as_str()) {
            return Err(self.range_error(p, "Invalid roundingMode".into()));
        }
        if !crate::temporal_date_time_difference::difference_increment_is_valid(
            increment as f64,
            smallest,
            crate::temporal_date_time_difference::DifferenceDomain::ZonedDateTime,
        ) {
            return Err(self.range_error(p, "Invalid roundingIncrement".into()));
        }
        Ok(ZonedDateTimeDifferenceOptions {
            largest,
            smallest,
            increment,
            rounding_mode,
        })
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
        let sign = rounded.signum();
        let mut remainder = rounded.unsigned_abs() as i128;
        let mut time = [0_i128; ZONED_TIME_FIELD_COUNT];
        let scales = crate::temporal_date_arithmetic::TIME_UNIT_NANOSECOND_SCALES;
        for (index, scale) in scales.into_iter().enumerate() {
            time[index] = remainder / scale;
            remainder %= scale;
        }
        let first_unit = zoned_date_time_unit_rank(options.largest)
            .saturating_sub(zoned_date_time_unit_rank("hour"));
        if first_unit != 0 {
            time[first_unit] += time[..first_unit]
                .iter()
                .zip(scales.iter().take(first_unit))
                .map(|(value, scale)| value * scale)
                .sum::<i128>()
                / scales[first_unit];
            time[..first_unit].fill(0);
        }
        let mut fields = [0.0; TEMPORAL_DURATION_FIELDS];
        for (index, value) in time.into_iter().enumerate() {
            fields[index + crate::temporal_date_arithmetic::DURATION_HOURS_FIELD] =
                (value * sign) as f64;
        }
        self.make_temporal_duration(p, fields)
    }
}

