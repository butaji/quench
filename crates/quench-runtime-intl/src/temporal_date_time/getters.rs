use super::*;

#[quench_macros::ext(TemporalDateTimeGettersVm)]
impl Vm {
    /// The calendar view of a PlainDateTime: its date, its calendar and that date's calendar fields.
    pub(crate) fn temporal_plain_date_time_view(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<CalendarView, JsError> {
        let (date, _, calendar) = self.temporal_plain_date_time_slots(p, this)?;
        Ok(CalendarView::new(date, calendar))
    }

    /// The wall-clock field named by `field`.
    pub(crate) fn temporal_plain_date_time_clock_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        field: ClockField,
    ) -> Result<Value, JsError> {
        let (_, time, _) = self.temporal_plain_date_time_slots(p, this)?;
        Ok(Value::number(f64::from(field.read(time))))
    }
}
