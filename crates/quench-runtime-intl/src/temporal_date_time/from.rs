use super::*;

#[quench_macros::ext(TemporalDateTimeFromVm)]
impl Vm {
    pub(super) fn temporal_plain_date_time_from(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        if self.is_object_like(value) {
            return self.temporal_plain_date_time_from_object(p, constructor, value, args);
        }
        if !self.is_string(value) {
            return Err(self.type_error(p, "Invalid PlainDateTime".into()));
        }
        self.temporal_plain_date_time_from_string(p, constructor, value, args)
    }

    fn temporal_plain_date_time_from_object(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        value: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if !matches!(
            self.heap_reads().get(value),
            Some(
                Cell::TemporalPlainDateTime { .. }
                    | Cell::TemporalPlainDate { .. }
                    | Cell::TemporalZonedDateTime { .. }
            )
        ) {
            return self.temporal_plain_date_time_from_bag(p, constructor, value, args);
        }
        let plain_date_constructor = self.native_value(Native::TemporalPlainDate);
        let date = self.temporal_plain_date_from(p, plain_date_constructor, &[value])?;
        let (year, month, day, calendar) = self.temporal_plain_date_slots(p, date)?;
        let time = crate::temporal_plain_date_time_conversion::to_date_time(
            self,
            p,
            value,
            args.get(1).copied().unwrap_or(Value::UNDEFINED),
        )?;
        let args = self.plain_date_time_arguments(year, month, day, time, calendar);
        self.temporal_plain_date_time_construct(p, &args, constructor)
    }

    fn temporal_plain_date_time_from_string(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        value: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let text = self.to_string(p, value)?;
        let (date, calendar) = crate::temporal_date_parse::parse_plain_date_string(&text)
            .ok_or_else(|| self.range_error(p, "Invalid PlainDateTime string".into()))?;
        let base = text.split('[').next().unwrap_or(&text);
        let time = if let Some((_, time)) = base.split_once(['T', 't', ' ']) {
            let time = self.allocate_string(time.to_owned().into());
            crate::temporal_plain_date_time_conversion::parse_time_string(self, p, time)?
        } else {
            [0; TIME_COMPONENT_COUNT]
        };
        let _ = self.plain_date_overflow(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
        let args = self.plain_date_time_arguments(date.year, date.month, date.day, time, calendar);
        self.temporal_plain_date_time_construct(p, &args, constructor)
    }

    fn temporal_plain_date_time_from_bag(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        bag: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (calendar, fields) = self.read_plain_date_time_fields(p, bag, false)?;
        let overflow =
            self.plain_date_overflow(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
        let resolved = self.resolve_plain_date_time_fields(p, calendar, fields, overflow, true)?;
        self.make_plain_date_time(
            p,
            constructor,
            resolved.0,
            resolved.1,
            resolved.2,
            resolved.3,
            resolved.4,
        )
    }
}
