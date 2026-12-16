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

    /// The clock record of a PlainDateTime: its wall-clock time.
    pub(crate) fn temporal_plain_date_time_clock(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<[u32; 6], JsError> {
        Ok(self.temporal_plain_date_time_slots(p, this)?.1)
    }
}
