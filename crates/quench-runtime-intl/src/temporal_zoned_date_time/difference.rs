use super::*;

#[quench_macros::ext(TemporalZonedDateTimeDifferenceVm)]
impl Vm {
    fn temporal_zoned_date_time_difference(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(Cell::TemporalZonedDateTime {
            instant,
            calendar: left_calendar,
            ..
        }) = self.heap_reads().get(this)
        else {
            return Err(self.type_error(
                p,
                "Temporal.ZonedDateTime method called on incompatible receiver".into(),
            ));
        };
        let left = ZonedDateTimeRecord {
            epoch_nanoseconds: instant.epoch_nanoseconds,
            time_zone: instant.time_zone.clone(),
            calendar: left_calendar.to_string(),
        };
        let other = self.temporal_zoned_date_time_compare_record(
            p,
            args.first().copied().unwrap_or(Value::UNDEFINED),
        )?;
        let options = self.temporal_zoned_date_time_difference_options(
            p,
            args.get(1).copied().unwrap_or(Value::UNDEFINED),
        )?;
        if left.calendar != other.calendar {
            return Err(self.range_error(p, "ZonedDateTime calendars do not match".into()));
        }
        if zoned_date_time_unit_rank(options.largest) >= zoned_date_time_unit_rank("hour") {
            return self.zoned_date_time_time_difference(p, native, &left, &other, &options);
        }
        if !zoned_time_zones_equivalent(&left.time_zone, &other.time_zone) {
            return Err(self.range_error(p, "ZonedDateTime time zones do not match".into()));
        }
        if left.epoch_nanoseconds == other.epoch_nanoseconds {
            return self.make_temporal_duration(p, [0.0; TEMPORAL_DURATION_FIELDS]);
        }
        self.zoned_date_time_calendar_difference(p, native, &left, &other, &options)
    }

    fn zoned_date_time_calendar_difference(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        left: &ZonedDateTimeRecord,
        right: &ZonedDateTimeRecord,
        options: &ZonedDateTimeDifferenceOptions,
    ) -> Result<Value, JsError> {
        if zoned_date_time_unit_rank(options.smallest) >= zoned_date_time_unit_rank("hour") {
            let sign = if native == Native::TemporalZonedDateTimeSince {
                -1
            } else {
                1
            };
            let quantum = zoned_date_time_unit_nanoseconds(options.smallest)
                .expect("validated time rounding unit")
                * options.increment;
            let rounded_delta = quench_temporal::round_temporal_nanoseconds(
                (right.epoch_nanoseconds - left.epoch_nanoseconds) * sign,
                quantum,
                &options.rounding_mode,
            ) * quantum
                * sign;
            if let (Some([sy, sm, sd, ..]), Some([ey, em, ed, ..]), Some([ry, rm, rd, ..])) = (
                zoned_date_time_fields(left.epoch_nanoseconds, &left.time_zone),
                zoned_date_time_fields(right.epoch_nanoseconds, &left.time_zone),
                zoned_date_time_fields(left.epoch_nanoseconds + rounded_delta, &left.time_zone),
            ) && (sy, sm, sd) == (ey, em, ed)
                && (sy, sm, sd) == (ry, rm, rd)
            {
                // No calendar boundary is crossed before or after rounding;
                // elapsed time remains authoritative even during an overlap.
                return self.zoned_date_time_time_difference(p, native, left, right, options);
            }
        }
        if options.smallest == "nanosecond"
            && options.increment == MIN_ROUNDING_INCREMENT
            && self.zoned_date_time_difference_uses_local_endpoints(left, right)
        {
            return self
                .zoned_date_time_calendar_difference_unrounded(p, native, left, right, options);
        }
        let date_time_constructor = self.temporal_plain_date_time_constructor(p)?;
        let left_date_time =
            self.zoned_date_time_local_plain_date_time(p, date_time_constructor, left)?;
        let other_date_time =
            self.zoned_date_time_local_plain_date_time(p, date_time_constructor, right)?;
        let internal_options = self.object();
        for (name, value) in [
            ("largestUnit", options.largest),
            ("smallestUnit", options.smallest),
            ("roundingMode", options.rounding_mode.as_str()),
        ] {
            let atom = self.intern_atom(name);
            let value = self.allocate_string(value.into());
            self.set_property(internal_options, atom, value)?;
        }
        let increment_atom = self.intern_atom("roundingIncrement");
        self.set_property(
            internal_options,
            increment_atom,
            Value::number(options.increment as f64),
        )?;
        let date_time_native = if native == Native::TemporalZonedDateTimeSince {
            Native::TemporalPlainDateTimeSince
        } else {
            Native::TemporalPlainDateTimeUntil
        };
        self.temporal_plain_date_time_difference(
            p,
            date_time_native,
            left_date_time,
            &[other_date_time, internal_options],
        )
    }

    fn zoned_date_time_difference_uses_local_endpoints(
        &self,
        left: &ZonedDateTimeRecord,
        right: &ZonedDateTimeRecord,
    ) -> bool {
        let supports_iso_endpoints = matches!(left.calendar.as_str(), "iso8601" | "gregory");
        let uses_variable_offset = !left.time_zone.starts_with(['+', '-'])
            && quench_temporal::timezone_primary_name(&left.time_zone) != "UTC";
        let within_plain_date_time_range = [left.epoch_nanoseconds, right.epoch_nanoseconds]
            .into_iter()
            .all(|epoch| epoch.unsigned_abs() < MAX_EPOCH_NANOSECONDS as u128);
        supports_iso_endpoints && uses_variable_offset && within_plain_date_time_range
    }

    fn zoned_date_time_calendar_difference_unrounded(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        left: &ZonedDateTimeRecord,
        right: &ZonedDateTimeRecord,
        options: &ZonedDateTimeDifferenceOptions,
    ) -> Result<Value, JsError> {
        let (start, target) = (left, right);
        let operation_sign = if native == Native::TemporalZonedDateTimeSince {
            -1
        } else {
            1
        };
        let (mut fields, endpoint_epoch) =
            self.zoned_date_time_date_difference(p, start, target, options)?;
        let residual = target
            .epoch_nanoseconds
            .checked_sub(endpoint_epoch)
            .ok_or_else(|| self.range_error(p, "Invalid ZonedDateTime difference".into()))?;
        let mut remainder = residual.unsigned_abs() as i128;
        for (index, scale) in crate::temporal_date_arithmetic::TIME_UNIT_NANOSECOND_SCALES
            .into_iter()
            .enumerate()
        {
            let value = remainder / scale;
            fields[index + crate::temporal_date_arithmetic::DURATION_HOURS_FIELD] = if value == 0 {
                0.0
            } else {
                (value * residual.signum() * operation_sign) as f64
            };
            remainder %= scale;
        }
        for field in &mut fields[..=crate::temporal_date_arithmetic::DURATION_DAYS_FIELD] {
            if *field != 0.0 {
                *field *= operation_sign as f64;
            }
        }
        self.make_temporal_duration(p, fields)
    }

    fn zoned_date_time_date_difference(
        &mut self,
        p: &ResidualProgram,
        start: &ZonedDateTimeRecord,
        target: &ZonedDateTimeRecord,
        options: &ZonedDateTimeDifferenceOptions,
    ) -> Result<([f64; 10], i128), JsError> {
        let [sy, sm, sd, start_time @ ..] =
            zoned_date_time_fields(start.epoch_nanoseconds, &start.time_zone)
                .ok_or_else(|| self.range_error(p, "Invalid ZonedDateTime difference".into()))?;
        let [ey, em, ed, end_time @ ..] =
            zoned_date_time_fields(target.epoch_nanoseconds, &start.time_zone)
                .ok_or_else(|| self.range_error(p, "Invalid ZonedDateTime difference".into()))?;
        let start_date = crate::temporal_date::IsoDate {
            year: sy,
            month: sm as u32,
            day: sd as u32,
        };
        let end_date = crate::temporal_date::IsoDate {
            year: ey,
            month: em as u32,
            day: ed as u32,
        };
        if start_date == end_date {
            return Ok(([0.0; TEMPORAL_DURATION_FIELDS], start.epoch_nanoseconds));
        }
        let direction = (target.epoch_nanoseconds - start.epoch_nanoseconds).signum();
        let wall_direction = i128::from(end_time.cmp(&start_time) as i8);
        // DifferenceZonedDateTime bounds corrections to the target date:
        // forward differences permit two corrections, backward ones one.
        const MAX_FORWARD_DAY_CORRECTION: i128 = 2;
        const MAX_BACKWARD_DAY_CORRECTION: i128 = 1;
        let maximum = if direction > 0 {
            MAX_FORWARD_DAY_CORRECTION
        } else {
            MAX_BACKWARD_DAY_CORRECTION
        };
        let first = i128::from(wall_direction == -direction);
        for correction in first..=maximum {
            let intermediate = quench_temporal::add_iso_date(
                end_date.into(),
                (0, 0, 0, (-direction * correction) as i64),
                true,
            )
            .ok_or_else(|| self.range_error(p, "Invalid ZonedDateTime difference".into()))?;
            let endpoint = zoned_local_epoch_from_iso_fields(
                intermediate.into(),
                start_time.map(|field| field as u32),
                &start.time_zone,
                "compatible",
            )
            .ok_or_else(|| self.range_error(p, "Invalid ZonedDateTime difference".into()))?;
            if (target.epoch_nanoseconds - endpoint).signum() == -direction {
                continue;
            }
            let days = quench_temporal::days_from_civil(intermediate)
                - quench_temporal::days_from_civil(start_date.into());
            let date_fields = match options.largest {
                "year" | "month" => quench_intl::calendar_date_difference(
                    (start_date.year, start_date.month, start_date.day),
                    (intermediate.year, intermediate.month, intermediate.day),
                    &start.calendar,
                    if options.largest == "year" {
                        quench_intl::CalendarDifferenceUnit::Years
                    } else {
                        quench_intl::CalendarDifferenceUnit::Months
                    },
                    quench_intl::CalendarDifferenceDirection::Until,
                )
                .ok_or_else(|| self.range_error(p, "Invalid ZonedDateTime difference".into()))?,
                "week" => (
                    0,
                    0,
                    days / crate::temporal_date::ISO_DAYS_PER_WEEK,
                    days % crate::temporal_date::ISO_DAYS_PER_WEEK,
                ),
                "day" => (0, 0, 0, days),
                _ => unreachable!("validated calendar difference unit"),
            };
            let mut fields = [0.0; TEMPORAL_DURATION_FIELDS];
            for (field, value) in
                fields
                    .iter_mut()
                    .zip([date_fields.0, date_fields.1, date_fields.2, date_fields.3])
            {
                *field = value as f64;
            }
            return Ok((fields, endpoint));
        }
        Err(self.range_error(p, "Invalid ZonedDateTime difference".into()))
    }
}

