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

    /// The `Temporal.PlainDate` natives outside the with, from, compare and equals group.
    pub(super) fn temporal_plain_date_native_other(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainDate => {
                Err(self.type_error(p, "Temporal.PlainDate requires new".into()))
            }
            Native::TemporalPlainDateValueOf => Err(self.type_error(
                p,
                "Temporal.PlainDate.prototype.valueOf is not allowed".into(),
            )),
            Native::TemporalPlainDateToString => {
                let (year, month, day, calendar) = self.temporal_plain_date_slots(p, this)?;
                let text = self.temporal_plain_date_to_string(
                    p,
                    year,
                    month,
                    day,
                    &calendar,
                    args.first().copied().unwrap_or(Value::UNDEFINED),
                )?;
                Ok(self.allocate_string(text.into()))
            }
            Native::TemporalPlainDateToJSON => {
                let (year, month, day, _) = self.temporal_plain_date_slots(p, this)?;
                Ok(self.allocate_string(format_iso_date(year, month, day).into()))
            }
            _ => self.temporal_plain_date_projection_native(p, native, this, args),
        }
    }

    /// The `Temporal.PlainDate` conversions to other types, and the field getters.
    fn temporal_plain_date_projection_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalPlainDateToLocaleString => {
                self.temporal_to_locale_string(p, this, args)
            }
            Native::TemporalPlainDateToPlainDateTime => {
                crate::temporal_plain_date_time_conversion::convert(self, p, this, args)
            }
            Native::TemporalPlainDateToPlainMonthDay => {
                crate::temporal_date_projection::to_plain_month_day(self, p, this)
            }
            Native::TemporalPlainDateToPlainYearMonth => {
                crate::temporal_date_projection::to_plain_year_month(self, p, this)
            }
            Native::TemporalPlainDateToZonedDateTime => {
                crate::temporal_date_projection::to_zoned_date_time(self, p, this, args)
            }
            _ => self.temporal_plain_date_getter(p, native, this),
        }
    }
}
