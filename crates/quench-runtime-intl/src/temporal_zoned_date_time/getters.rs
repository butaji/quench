use super::with::clock_fields;
use super::*;

#[quench_macros::ext(TemporalZonedDateTimeGettersVm)]
impl Vm {
    /// The local fields of an epoch in a zone.
    pub(super) fn zoned_local_fields(
        &mut self,
        p: &ResidualProgram,
        epoch: i128,
        zone: &str,
    ) -> Result<[i32; 9], JsError> {
        zoned_date_time_fields(epoch, zone)
            .ok_or_else(|| self.range_error(p, "Invalid epochNanoseconds".into()))
    }

    /// The calendar view of a ZonedDateTime: its local date, its calendar and that date's calendar fields.
    pub(crate) fn temporal_zoned_date_time_view(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<CalendarView, JsError> {
        let ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone,
            calendar,
        } = self.zoned_receiver(p, this)?;
        let [year, month, day, ..] = self.zoned_local_fields(p, epoch_nanoseconds, &time_zone)?;
        Ok(CalendarView::new(zoned_iso_date(year, month, day), calendar))
    }

    /// The clock field at `index` of the receiver's local time, in `clock_fields` order.
    pub(crate) fn zoned_clock_field(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        index: usize,
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone,
            ..
        } = self.zoned_receiver(p, this)?;
        let fields = self.zoned_local_fields(p, epoch_nanoseconds, &time_zone)?;
        Ok(Value::number(f64::from(clock_fields(fields)[index])))
    }

    pub(super) fn temporal_zoned_date_time_epoch_nanoseconds_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord { epoch_nanoseconds, .. } = self.zoned_receiver(p, this)?;
        Ok(self.allocate_cell(Cell::bigint(epoch_nanoseconds.into())))
    }

    pub(super) fn temporal_zoned_date_time_epoch_milliseconds_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord { epoch_nanoseconds, .. } = self.zoned_receiver(p, this)?;
        Ok(Value::number(
            epoch_nanoseconds.div_euclid(i128::from(NANOSECONDS_PER_MILLISECOND)) as f64,
        ))
    }

    pub(super) fn temporal_zoned_date_time_hours_in_day_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone,
            ..
        } = self.zoned_receiver(p, this)?;
        self.zoned_hours_in_day(p, epoch_nanoseconds, &time_zone)
    }

    pub(super) fn temporal_zoned_date_time_offset_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone,
            ..
        } = self.zoned_receiver(p, this)?;
        let offset = timezone_offset_nanoseconds(&time_zone, epoch_nanoseconds)
            .ok_or_else(|| self.range_error(p, "Invalid time-zone offset".into()))?;
        Ok(self.allocate_string(format_offset_nanoseconds(offset).into()))
    }

    pub(super) fn temporal_zoned_date_time_offset_nanoseconds_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone,
            ..
        } = self.zoned_receiver(p, this)?;
        let offset = timezone_offset_nanoseconds(&time_zone, epoch_nanoseconds)
            .ok_or_else(|| self.range_error(p, "Invalid time-zone offset".into()))?;
        Ok(Value::number(offset as f64))
    }

    pub(super) fn temporal_zoned_date_time_time_zone_id_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord { time_zone, .. } = self.zoned_receiver(p, this)?;
        Ok(self.allocate_string(time_zone.into()))
    }
}
