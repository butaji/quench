use super::*;

#[quench_macros::ext(TemporalDateGettersVm)]
impl Vm {
    /// The calendar view of a PlainDate: its date, its calendar and that date's calendar fields.
    pub(crate) fn temporal_plain_date_view(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<CalendarView, JsError> {
        let (year, month, day, calendar) = self.temporal_plain_date_slots(p, this)?;
        Ok(CalendarView::new(IsoDate { year, month, day }, calendar))
    }
}
