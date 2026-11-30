use super::*;

#[quench_macros::ext(TemporalDateTimeNativeVm)]
impl Vm {
    pub(super) fn temporal_plain_date_time_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainDateTimeFrom => {
                let constructor = self.temporal_plain_date_time_constructor(p)?;
                self.temporal_plain_date_time_from(p, constructor, args)
            }
            Native::TemporalPlainDateTimeCompare => self.temporal_plain_date_time_compare(p, args),
            Native::TemporalPlainDateTimeEquals => {
                self.temporal_plain_date_time_equals(p, this, args)
            }
            Native::TemporalPlainDateTimeAdd | Native::TemporalPlainDateTimeSubtract => {
                self.temporal_plain_date_time_arithmetic(p, native, this, args)
            }
            Native::TemporalPlainDateTimeRound => {
                self.temporal_plain_date_time_round(p, this, args)
            }
            Native::TemporalPlainDateTimeUntil | Native::TemporalPlainDateTimeSince => {
                self.temporal_plain_date_time_difference(p, native, this, args)
            }
            _ => self.temporal_plain_date_time_other_native(p, native, this, args),
        }
    }

    fn temporal_plain_date_time_other_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainDateTimeWith => self.temporal_plain_date_time_with(p, this, args),
            Native::TemporalPlainDateTimeWithCalendar => {
                self.temporal_plain_date_time_with_calendar(p, this, args)
            }
            Native::TemporalPlainDateTimeWithPlainTime => {
                self.temporal_plain_date_time_with_plain_time(p, this, args)
            }
            _ => self.temporal_plain_date_time_conversion_native(p, native, this, args),
        }
    }

    fn temporal_plain_date_time_conversion_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainDateTime => {
                Err(self.type_error(p, "Temporal.PlainDateTime requires new".into()))
            }
            Native::TemporalPlainDateTimeValueOf => {
                Err(self.type_error(p, "Cannot convert PlainDateTime to a number".into()))
            }
            Native::TemporalPlainDateTimeToString | Native::TemporalPlainDateTimeToJSON => {
                self.temporal_plain_date_time_to_text(p, native, this, args)
            }
            Native::TemporalPlainDateTimeToPlainDate => {
                let (date, _, calendar) = self.temporal_plain_date_time_slots(p, this)?;
                let constructor = self.temporal_plain_date_constructor(p)?;
                self.make_temporal_plain_date(p, date, calendar, constructor)
            }
            Native::TemporalPlainDateTimeToPlainTime => {
                let (_, time, _) = self.temporal_plain_date_time_slots(p, this)?;
                let args = time.map(|value| Value::number(f64::from(value)));
                self.temporal_plain_time_construct(p, &args)
            }
            Native::TemporalPlainDateTimeToZonedDateTime => {
                self.temporal_plain_date_time_to_zoned_date_time(p, this, args)
            }
            _ => self.temporal_plain_date_time_getter(p, native, this),
        }
    }

    fn temporal_plain_date_time_to_text(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (date, time, calendar) = self.temporal_plain_date_time_slots(p, this)?;
        let options = crate::temporal_instant_format::read_options(
            self,
            p,
            if native == Native::TemporalPlainDateTimeToJSON {
                Value::UNDEFINED
            } else {
                args.first().copied().unwrap_or(Value::UNDEFINED)
            },
            true,
        )?;
        let total = crate::temporal_zoned_date_time::local_epoch_from_iso_fields(date, time);
        let text = crate::temporal_instant_format::format_temporal_datetime(
            total,
            &options,
            Some(&calendar),
            "",
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainDateTime".into()))?;
        Ok(self.allocate_string(text.into()))
    }
}
