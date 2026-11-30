use super::*;

#[quench_macros::ext(TemporalDateFromVm)]
impl Vm {
    pub(super) fn temporal_plain_date_from(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let options = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let (date, calendar) = match self.plain_date_from_temporal_cell(p, value, options)? {
            Some(source) => source,
            None => self.plain_date_from_text_or_bag(p, value, options)?,
        };
        self.make_temporal_plain_date(p, date, calendar, constructor)
    }

    /// The date and calendar of a PlainDate, PlainDateTime or ZonedDateTime argument.
    fn plain_date_from_temporal_cell(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        options: Value,
    ) -> Result<Option<(IsoDate, String)>, JsError> {
        if let Some(source) = self.plain_date_from_plain_cell(p, value, options)? {
            return Ok(Some(source));
        }
        self.plain_date_from_zoned_cell(p, value, options)
    }

    /// The date and calendar of a PlainDate or PlainDateTime argument.
    fn plain_date_from_plain_cell(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        options: Value,
    ) -> Result<Option<(IsoDate, String)>, JsError> {
        if let Some(Cell::TemporalPlainDate {
            year,
            month,
            day,
            calendar,
            ..
        }) = self.heap_reads().get(value)
        {
            let (year, month, day, calendar) = (*year, *month, *day, calendar.to_string());
            let date = self.checked_source_date(p, options, year, month as i32, day as i32)?;
            return Ok(Some((date, calendar)));
        }
        if let Some(Cell::TemporalPlainDateTime {
            date_time,
            calendar,
            ..
        }) = self.heap_reads().get(value)
        {
            let (date, calendar) = (date_time.date, calendar.to_string());
            let date =
                self.checked_source_date(p, options, date.0, date.1 as i32, date.2 as i32)?;
            return Ok(Some((date, calendar)));
        }
        Ok(None)
    }

    /// The date and calendar of a ZonedDateTime argument, read in its time zone.
    fn plain_date_from_zoned_cell(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        options: Value,
    ) -> Result<Option<(IsoDate, String)>, JsError> {
        let Some(Cell::TemporalZonedDateTime {
            instant, calendar, ..
        }) = self.heap_reads().get(value)
        else {
            return Ok(None);
        };
        let (epoch_nanoseconds, time_zone, calendar) = (
            instant.epoch_nanoseconds,
            instant.time_zone.clone(),
            calendar.to_string(),
        );
        let _ = self.plain_date_overflow(p, options)?;
        let fields =
            crate::temporal_zoned_date_time::zoned_date_time_fields(epoch_nanoseconds, &time_zone)
                .ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()))?;
        let [year, month, day, ..] = fields;
        let date = checked_iso_date(year, month, day)
            .ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()))?;
        Ok(Some((date, calendar)))
    }

    /// Checks the overflow option, then the date it names.
    fn checked_source_date(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        year: i32,
        month: i32,
        day: i32,
    ) -> Result<IsoDate, JsError> {
        let _ = self.plain_date_overflow(p, options)?;
        checked_iso_date(year, month, day)
            .ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()))
    }

    /// The date and calendar of a PlainDate string or property bag argument.
    fn plain_date_from_text_or_bag(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        options: Value,
    ) -> Result<(IsoDate, String), JsError> {
        if let Some(text) = self.heap_reads().string(value) {
            let text = text.host_string().to_owned();
            let (date, calendar) = temporal_date_parse::parse_plain_date_string(&text)
                .ok_or_else(|| self.range_error(p, "Invalid calendar".into()))?;
            let _ = self.plain_date_overflow(p, options)?;
            Ok((date, calendar))
        } else if self.is_object_like(value) {
            self.plain_date_from_bag(p, value, options)
        } else {
            Err(self.type_error(p, "Invalid PlainDate".into()))
        }
    }
}
