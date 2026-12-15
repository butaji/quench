use super::*;

#[quench_macros::ext(TemporalDateNativeVm)]
impl Vm {
    fn temporal_plain_date_compare(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let constructor = self.native_value(Native::TemporalPlainDate);
        let left_args = [args.first().copied().unwrap_or(Value::UNDEFINED)];
        let right_args = [args.get(1).copied().unwrap_or(Value::UNDEFINED)];
        let left = self.temporal_plain_date_from(p, constructor, &left_args)?;
        let right = self.temporal_plain_date_from(p, constructor, &right_args)?;
        let left = self.temporal_plain_date_slots(p, left)?;
        let right = self.temporal_plain_date_slots(p, right)?;
        let ordering = (left.0, left.1, left.2).cmp(&(right.0, right.1, right.2));
        Ok(Value::number(f64::from(ordering as i8)))
    }

    fn temporal_plain_date_equals(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let left = self.temporal_plain_date_slots(p, this)?;
        let native_temporal_plain_date = self.native_value(Native::TemporalPlainDate);
        let right_value = self.temporal_plain_date_from(p, native_temporal_plain_date, args)?;
        let right = self.temporal_plain_date_slots(p, right_value)?;
        Ok(if left == right {
            Value::TRUE
        } else {
            Value::FALSE
        })
    }

    /// PlainDate.prototype.toString: the ISO date text, with the calendar annotation the options name.
    pub(super) fn temporal_plain_date_to_string_method(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (year, month, day, calendar) = self.temporal_plain_date_slots(p, this)?;
        let text = self.temporal_plain_date_to_string(
            p,
            year,
            month,
            day,
            calendar,
            args.first().copied().unwrap_or(Value::UNDEFINED),
        )?;
        Ok(self.allocate_string(text.into()))
    }

    /// PlainDate.prototype.toJSON: the ISO date text.
    pub(super) fn temporal_plain_date_to_json(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let (year, month, day, _) = self.temporal_plain_date_slots(p, this)?;
        Ok(self.allocate_string(format_iso_date(year, month, day).into()))
    }
}
