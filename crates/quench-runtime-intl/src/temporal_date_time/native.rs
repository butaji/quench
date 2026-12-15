use super::*;

#[quench_macros::ext(TemporalDateTimeNativeVm)]
impl Vm {
    /// PlainDateTime.prototype.toString and toJSON: the date-time text, under the options given.
    pub(super) fn temporal_plain_date_time_to_text(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        options: Value,
    ) -> Result<Value, JsError> {
        let (date, time, calendar) = self.temporal_plain_date_time_slots(p, this)?;
        let options = crate::temporal_instant_format::read_options(self, p, options, true)?;
        let total = crate::temporal_zoned_date_time::local_epoch_from_iso_fields(date, time);
        let text = crate::temporal_instant_format::format_temporal_datetime(
            total,
            &options,
            Some(calendar),
            "",
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainDateTime".into()))?;
        Ok(self.allocate_string(text.into()))
    }

    pub(super) fn temporal_plain_date_time_to_plain_date(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (date, _, calendar) = self.temporal_plain_date_time_slots(p, this)?;
        let constructor = self.temporal_plain_date_constructor(p)?;
        self.make_temporal_plain_date(p, date, calendar, constructor)
    }

    pub(super) fn temporal_plain_date_time_to_plain_time(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (_, time, _) = self.temporal_plain_date_time_slots(p, this)?;
        let args = time.map(|value| Value::number(f64::from(value)));
        self.temporal_plain_time_construct(p, &args)
    }
}
