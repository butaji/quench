use super::*;

/// The instant and zone of a zoned Temporal value, carried into its formatter.
pub(crate) struct ZonedLocaleParts {
    epoch_nanoseconds: i128,
    time_zone: String,
    calendar: String,
}

#[quench_macros::ext(IntlDatetimeTemporalVm)]
impl Vm {
    /// The defaults a Temporal value's `toLocaleString` uses, with its zone when it has one.
    fn temporal_locale_defaults(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<(DateTimeDefaults, Option<ZonedLocaleParts>), JsError> {
        if self.temporal_plain_time_fields(this).is_some() {
            return Ok((DateTimeDefaults::Temporal(PLAIN_TIME_DEFAULTS), None));
        }
        match self.heap_reads().get(this) {
            Some(Cell::TemporalPlainDate { .. }) => {
                Ok((DateTimeDefaults::Temporal(PLAIN_DATE_DEFAULTS), None))
            }
            Some(Cell::TemporalPlainDateTime { .. } | Cell::TemporalInstant { .. }) => {
                Ok((DateTimeDefaults::Temporal(DATE_TIME_DEFAULTS), None))
            }
            Some(Cell::TemporalPlainMonthDay { .. }) => {
                Ok((DateTimeDefaults::Temporal(PLAIN_MONTH_DAY_DEFAULTS), None))
            }
            Some(Cell::TemporalPlainYearMonth { .. }) => {
                Ok((DateTimeDefaults::Temporal(PLAIN_YEAR_MONTH_DEFAULTS), None))
            }
            Some(Cell::TemporalZonedDateTime {
                instant, calendar, ..
            }) => {
                let zoned = ZonedLocaleParts {
                    epoch_nanoseconds: instant.epoch_nanoseconds,
                    time_zone: instant.time_zone.clone(),
                    calendar: calendar.to_string(),
                };
                Ok((
                    DateTimeDefaults::TemporalZonedDateTime(ZONED_DATE_TIME_DEFAULTS),
                    Some(zoned),
                ))
            }
            _ => Err(self.type_error(p, "Invalid Temporal value".into())),
        }
    }

    /// Formats a zoned value's instant in its own zone, after checking its calendar matches the
    /// formatter's.
    fn format_zoned_instant(
        &mut self,
        p: &ResidualProgram,
        formatter: Value,
        zoned: ZonedLocaleParts,
    ) -> Result<Value, JsError> {
        let resolved = self
            .date_time_slot(formatter, DATE_TIME_FORMAT_RESOLVED_SLOT)
            .unwrap_or(Value::UNDEFINED);
        let formatter_calendar = self
            .date_time_option(resolved, "calendar")
            .and_then(|value| self.string_value(value))
            .unwrap_or_else(|| "gregory".into());
        let calendar = quench_intl::calendar_alias(&zoned.calendar);
        let formatter_calendar = quench_intl::calendar_alias(&formatter_calendar);
        if calendar != "iso8601" && calendar != formatter_calendar {
            return Err(self.range_error(
                p,
                "Temporal calendar does not match formatter calendar".into(),
            ));
        }
        let time_zone = normalize_time_zone_identifier(&zoned.time_zone)
            .ok_or_else(|| self.range_error(p, "Invalid time zone".into()))?;
        let time_zone = self.allocate_string(time_zone.into());
        self.set_date_time_property(resolved, "timeZone", time_zone)?;
        let instant = self.allocate_cell(Cell::TemporalInstant {
            object: Box::new(Self::empty_object(self.prototypes.object_proto)),
            epoch_nanoseconds: Box::new(zoned.epoch_nanoseconds),
        });
        self.call_stack.active_call_roots.push(instant);
        let result = self.date_time_format(p, formatter, &[instant]);
        self.call_stack.active_call_roots.pop();
        result
    }
}
