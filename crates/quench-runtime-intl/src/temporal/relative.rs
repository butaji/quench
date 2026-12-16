use quench_temporal::Arithmetic;
use super::*;

use crate::temporal_instant::ZONED_FIELD_COUNT;

#[quench_macros::ext(TemporalRelativeVm)]
impl Vm {
    pub(super) fn relative_duration_is_out_of_range(
        &self,
        relative_date: &TemporalRelativeDate,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
    ) -> bool {
        if fields.iter().all(|value| *value == 0.0) {
            return false;
        }
        if relative_date.minimum_date_time_boundary {
            return true;
        }
        if duration_total_time_out_of_range(&fields[DURATION_DAYS_FIELD..]) {
            return true;
        }
        relative_date.zoned.as_ref().is_some_and(|zoned| {
            fields[..DURATION_HOURS_FIELD]
                .iter()
                .all(|value| *value == 0.0)
                && zoned
                    .epoch_nanoseconds
                    .checked_add(duration_nanos_from(fields, DURATION_DAYS_FIELD))
                    .is_none_or(|target| {
                        target.unsigned_abs()
                            >= crate::temporal_zoned_date_time::MAX_EPOCH_NANOSECONDS as u128
                    })
        })
    }

    pub(super) fn validate_zoned_relative_next_day(
        &mut self,
        p: &ResidualProgram,
        relative: &crate::temporal_zoned_date_time::ZonedDateTimeRecord,
    ) -> Result<(), JsError> {
        let receiver = self.allocate_cell(Cell::TemporalZonedDateTime {
            object: Box::new(Self::empty_object(self.proto.object)),
            instant: Box::new(quench_runtime::library_surface::ZonedInstant {
                epoch_nanoseconds: relative.epoch_nanoseconds,
                time_zone: relative.time_zone.clone(),
            }),
            calendar: relative.calendar,
        });
        let mut fields = [Value::number(0.0); TEMPORAL_DURATION_FIELDS];
        fields[DURATION_DAYS_FIELD] = Value::number(1.0);
        let duration = self.temporal_duration_construct(p, &fields)?;
        self.temporal_zoned_date_time_arithmetic(
            p,
            Arithmetic::Add,
            receiver,
            &[duration],
        )?;
        Ok(())
    }

    pub(super) fn relative_duration_nanoseconds(
        &mut self,
        p: &ResidualProgram,
        relative: &TemporalRelativeDate,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
    ) -> Result<i128, JsError> {
        let Some(zoned) = &relative.zoned else {
            return quench_temporal::relative_duration_nanoseconds(
                relative.iso_date,
                std::array::from_fn(|index| fields[index] as i128),
            )
            .ok_or_else(|| self.range_error(p, "Invalid relativeTo".into()));
        };
        let date_endpoint = self.zoned_date_endpoint(p, zoned, fields)?;
        date_endpoint
            .checked_add(duration_nanos_from(fields, DURATION_HOURS_FIELD))
            .and_then(|endpoint| endpoint.checked_sub(zoned.epoch_nanoseconds))
            .ok_or_else(|| self.range_error(p, "Invalid relativeTo".into()))
    }

    /// The epoch nanoseconds reached by adding the calendar and day fields to a zoned start.
    fn zoned_date_endpoint(
        &mut self,
        p: &ResidualProgram,
        zoned: &crate::temporal_zoned_date_time::ZonedDateTimeRecord,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
    ) -> Result<i128, JsError> {
        let date_fields: [Value; TEMPORAL_DURATION_FIELDS] = std::array::from_fn(|index| {
            Value::number(if index <= DURATION_DAYS_FIELD {
                fields[index]
            } else {
                0.0
            })
        });
        let date_duration = self.temporal_duration_construct(p, &date_fields)?;
        if !fields[..=DURATION_DAYS_FIELD]
            .iter()
            .any(|value| *value != 0.0)
        {
            return Ok(zoned.epoch_nanoseconds);
        }
        let receiver = self.allocate_zoned_record(zoned);
        let result = self.temporal_zoned_date_time_arithmetic(
            p,
            Arithmetic::Add,
            receiver,
            &[date_duration],
        )?;
        let Some(Cell::TemporalZonedDateTime { instant, .. }) = self.heap_reads().get(result)
        else {
            return Err(self.range_error(p, "Invalid relativeTo".into()));
        };
        Ok(instant.epoch_nanoseconds)
    }

    pub(super) fn zoned_relative_day_balance(
        &mut self,
        p: &ResidualProgram,
        relative: &TemporalRelativeDate,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
    ) -> Result<(i128, i128, i128), JsError> {
        let Some(zoned) = &relative.zoned else {
            return Err(self.range_error(p, "relativeTo must be zoned".into()));
        };
        let actual = self.relative_duration_nanoseconds(p, relative, fields)?;
        if actual == 0 {
            return Ok((0, 0, crate::temporal_date_arithmetic::NANOS_PER_DAY));
        }
        let days = self.zoned_whole_days(p, relative, zoned, actual)?;
        let anchor = self.relative_duration_nanoseconds(p, relative, &day_field_duration(days))?;
        let next = self.relative_duration_nanoseconds(
            p,
            relative,
            &day_field_duration(days + actual.signum()),
        )?;
        let day_length = next
            .checked_sub(anchor)
            .map(i128::abs)
            .filter(|length| *length != 0)
            .ok_or_else(|| self.range_error(p, "Invalid relativeTo range".into()))?;
        Ok((days, actual - anchor, day_length))
    }

    /// The number of whole days from the zoned start toward the endpoint that `actual` reaches.
    fn zoned_whole_days(
        &mut self,
        p: &ResidualProgram,
        relative: &TemporalRelativeDate,
        zoned: &crate::temporal_zoned_date_time::ZonedDateTimeRecord,
        actual: i128,
    ) -> Result<i128, JsError> {
        let target_epoch = zoned
            .epoch_nanoseconds
            .checked_add(actual)
            .ok_or_else(|| self.range_error(p, "Invalid relativeTo range".into()))?;
        let start_fields = crate::temporal_zoned_date_time::zoned_date_time_fields(
            zoned.epoch_nanoseconds,
            &zoned.time_zone,
        )
        .ok_or_else(|| self.range_error(p, "Invalid relativeTo range".into()))?;
        let target_fields =
            crate::temporal_zoned_date_time::zoned_date_time_fields(target_epoch, &zoned.time_zone)
                .ok_or_else(|| self.range_error(p, "Invalid relativeTo range".into()))?;
        let mut days = i128::from(
            quench_temporal::days_from_civil(zoned_iso_date(&target_fields))
                - quench_temporal::days_from_civil(zoned_iso_date(&start_fields)),
        );
        let direction = actual.signum();
        loop {
            let candidate =
                self.relative_duration_nanoseconds(p, relative, &day_field_duration(days))?;
            let overshoots =
                (direction > 0 && candidate > actual) || (direction < 0 && candidate < actual);
            if !overshoots {
                return Ok(days);
            }
            days -= direction;
        }
    }

    pub(super) fn zoned_relative_month_total(
        &mut self,
        p: &ResidualProgram,
        relative: &TemporalRelativeDate,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
    ) -> Result<f64, JsError> {
        let actual = self.relative_duration_nanoseconds(p, relative, fields)?;
        if actual == 0 {
            return Ok(0.0);
        }
        let zoned = relative
            .zoned
            .as_ref()
            .expect("zoned relative date required");
        let mut months = self.whole_months_toward(p, relative, zoned, actual)?;
        let (anchor, next) = self.bracket_months(p, relative, actual, &mut months)?;
        let span = (next - anchor).abs();
        let numerator = months
            .checked_mul(span)
            .and_then(|base| base.checked_add(actual - anchor))
            .ok_or_else(|| self.range_error(p, "Invalid relativeTo range".into()))?;
        Ok(divide_duration_nanos(numerator, span))
    }

    /// The whole calendar months from the zoned start to the endpoint that `actual` reaches.
    fn whole_months_toward(
        &mut self,
        p: &ResidualProgram,
        relative: &TemporalRelativeDate,
        zoned: &crate::temporal_zoned_date_time::ZonedDateTimeRecord,
        actual: i128,
    ) -> Result<i128, JsError> {
        let endpoint = zoned
            .epoch_nanoseconds
            .checked_add(actual)
            .ok_or_else(|| self.range_error(p, "Invalid relativeTo range".into()))?;
        let target =
            crate::temporal_zoned_date_time::zoned_date_time_fields(endpoint, &zoned.time_zone)
                .ok_or_else(|| self.range_error(p, "Invalid relativeTo range".into()))?;
        let [target_year, target_month, target_day, ..] = target;
        let (_, months, _, _) = quench_intl::calendar_date_difference(
            (
                relative.iso_date.year,
                relative.iso_date.month,
                relative.iso_date.day,
            ),
            (target_year, target_month as u32, target_day as u32),
            zoned.calendar,
            quench_intl::CalendarDifferenceUnit::Months,
            quench_intl::DifferenceDirection::Until,
        )
        .ok_or_else(|| self.range_error(p, "Invalid relativeTo range".into()))?;
        Ok(i128::from(months))
    }

    pub(super) fn temporal_relative_date(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<TemporalRelativeDate, JsError> {
        if let Some(text) = self.heap_reads().string(value) {
            let text = text.host_string().to_owned();
            return self.relative_date_from_text(p, &text);
        }
        if let Some(Cell::TemporalPlainDate {
            year, month, day, ..
        }) = self.heap_reads().get(value)
        {
            return Ok(TemporalRelativeDate {
                iso_date: crate::temporal_date::IsoDate {
                    year: *year,
                    month: *month,
                    day: *day,
                },
                zoned: None,
                minimum_date_time_boundary: (*year, *month, *day)
                    == crate::temporal_plain_date_time_conversion::MIN_PLAIN_DATE_TIME_DATE,
            });
        }
        if !self.is_object_like(value) {
            return Err(self.type_error(p, "Invalid relativeTo".into()));
        }
        if matches!(
            self.heap_reads().get(value),
            Some(Cell::TemporalPlainDateTime { .. } | Cell::TemporalZonedDateTime { .. })
        ) {
            return self.relative_date_from_date_time(p, value);
        }
        self.relative_date_from_fields(p, value)
    }

    fn relative_date_from_text(
        &mut self,
        p: &ResidualProgram,
        text: &str,
    ) -> Result<TemporalRelativeDate, JsError> {
        let (date, zoned) = if text.contains(['T', 't']) {
            crate::temporal_zoned_date_time::parse_relative_date_details(text)
        } else {
            crate::temporal_date_parse::parse_plain_date_string(text).map(|(date, _)| (date, None))
        }
        .ok_or_else(|| self.range_error(p, "Invalid relativeTo".into()))?;
        Ok(TemporalRelativeDate {
            iso_date: crate::temporal_date::IsoDate {
                year: date.year,
                month: date.month,
                day: date.day,
            },
            zoned,
            minimum_date_time_boundary: (date.year, date.month, date.day)
                == crate::temporal_plain_date_time_conversion::MIN_PLAIN_DATE_TIME_DATE,
        })
    }

    fn relative_date_from_date_time(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<TemporalRelativeDate, JsError> {
        let constructor = self.temporal_intrinsic(p, "PlainDate")?;
        let date = self.temporal_plain_date_from(p, constructor, &[value])?;
        let (year, month, day, _) = self.temporal_plain_date_slots(p, date)?;
        let zoned = match self.heap_reads().get(value) {
            Some(Cell::TemporalZonedDateTime {
                instant, calendar, ..
            }) => Some(crate::temporal_zoned_date_time::ZonedDateTimeRecord {
                epoch_nanoseconds: instant.epoch_nanoseconds,
                time_zone: instant.time_zone.clone(),
                calendar: *calendar,
            }),
            _ => None,
        };
        Ok(TemporalRelativeDate {
            iso_date: crate::temporal_date::IsoDate { year, month, day },
            zoned,
            minimum_date_time_boundary: false,
        })
    }

    /// Rejects a UTC offset string that is not a valid offset.
    fn check_relative_offset(&mut self, p: &ResidualProgram, offset: Option<&str>) -> Result<(), JsError> {
        match offset {
            Some(offset) if !quench_temporal::valid_string_offset(offset) => {
                Err(self.range_error(p, "Invalid offset".into()))
            }
            _ => Ok(()),
        }
    }

    fn relative_date_from_fields(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<TemporalRelativeDate, JsError> {
        let (calendar_id, fields) = self.read_plain_date_time_fields(p, value, true)?;
        let offset = fields.text(BagField::Offset).map(str::to_owned);
        let timezone = fields.text(BagField::TimeZone).map(str::to_owned);
        let validate_time_bounds = fields.time().iter().any(Option::is_some)
            || offset.is_some()
            || timezone.is_some();
        let (year, month, day, calendar, time) = self.resolve_plain_date_time_fields(
            p,
            calendar_id,
            fields,
            quench_temporal::Overflow::Constrain,
            validate_time_bounds,
        )?;
        let minimum_date_time_boundary = (year, month, day)
            == crate::temporal_plain_date_time_conversion::MIN_PLAIN_DATE_TIME_DATE;
        let timezone = self.relative_time_zone(p, timezone)?;
        self.check_relative_offset(p, offset.as_deref())?;
        let date = crate::temporal_date::IsoDate { year, month, day };
        let zoned = match timezone {
            Some(time_zone) => Some(self.relative_zoned_record(
                p,
                date,
                time,
                offset.as_deref(),
                time_zone,
                calendar,
            )?),
            None => None,
        };
        Ok(TemporalRelativeDate {
            iso_date: crate::temporal_date::IsoDate { year, month, day },
            zoned,
            minimum_date_time_boundary,
        })
    }

    /// Finds the whole months whose span brackets `actual`, moving `months` to the lower one.
    fn bracket_months(
        &mut self,
        p: &ResidualProgram,
        relative: &TemporalRelativeDate,
        actual: i128,
        months: &mut i128,
    ) -> Result<(i128, i128), JsError> {
        let direction = actual.signum();
        let mut anchor =
            self.relative_duration_nanoseconds(p, relative, &month_field_duration(*months))?;
        while (actual - anchor) * direction < 0 {
            *months -= direction;
            anchor =
                self.relative_duration_nanoseconds(p, relative, &month_field_duration(*months))?;
        }
        let mut next = self.relative_duration_nanoseconds(
            p,
            relative,
            &month_field_duration(*months + direction),
        )?;
        while (actual - next) * direction >= 0 {
            *months += direction;
            anchor = next;
            next = self.relative_duration_nanoseconds(
                p,
                relative,
                &month_field_duration(*months + direction),
            )?;
        }
        Ok((anchor, next))
    }

    fn relative_time_zone(
        &mut self,
        p: &ResidualProgram,
        timezone: Option<String>,
    ) -> Result<Option<String>, JsError> {
        timezone
            .map(|timezone| {
                let timezone = self.allocate_string(timezone.into());
                self.temporal_timezone_id(p, timezone)
            })
            .transpose()
    }

    fn relative_zoned_record(
        &mut self,
        p: &ResidualProgram,
        date: crate::temporal_date::IsoDate,
        time: [i32; 6],
        offset: Option<&str>,
        time_zone: String,
        calendar: CalendarId,
    ) -> Result<crate::temporal_zoned_date_time::ZonedDateTimeRecord, JsError> {
        let epoch_nanoseconds = if let Some(offset) = offset {
            crate::temporal_zoned_date_time::relative_offset_epoch(date, time, &time_zone, offset)
                .ok_or_else(|| self.range_error(p, "Offset does not match time zone".into()))?
        } else {
            crate::temporal_zoned_date_time::zoned_local_epoch_from_iso_fields(
                date,
                time.map(|field| field as u32),
                &time_zone,
                "compatible",
            )
            .ok_or_else(|| self.range_error(p, "Invalid relativeTo".into()))?
        };
        Ok(crate::temporal_zoned_date_time::ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone,
            calendar,
        })
    }
}

#[derive(Clone)]
pub(super) struct TemporalRelativeDate {
    pub(super) iso_date: crate::temporal_date::IsoDate,
    pub(super) zoned: Option<crate::temporal_zoned_date_time::ZonedDateTimeRecord>,
    pub(super) minimum_date_time_boundary: bool,
}

/// The duration whose only nonzero field is the day count `days`.
pub(super) fn day_field_duration(days: i128) -> [f64; TEMPORAL_DURATION_FIELDS] {
    std::array::from_fn(|index| {
        if index == DURATION_DAYS_FIELD {
            days as f64
        } else {
            0.0
        }
    })
}

/// The duration whose only nonzero field is the month count `months`.
pub(super) fn month_field_duration(months: i128) -> [f64; TEMPORAL_DURATION_FIELDS] {
    std::array::from_fn(|index| {
        if index == DURATION_MONTHS_FIELD {
            months as f64
        } else {
            0.0
        }
    })
}

/// The ISO date at the front of a zoned date-time field array (year, month, day, ...).
fn zoned_iso_date(fields: &[i32; ZONED_FIELD_COUNT]) -> crate::temporal_date::IsoDate {
    let [year, month, day, ..] = *fields;
    crate::temporal_date::IsoDate {
        year,
        month: month as u32,
        day: day as u32,
    }
}
