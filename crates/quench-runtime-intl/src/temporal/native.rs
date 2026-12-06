use super::*;

const COMPARE_OPTIONS_ARG_INDEX: usize = 2;

#[quench_macros::ext(TemporalDurationNativeVm)]
impl Vm {
    pub(super) fn temporal_duration_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalDuration => {
                Err(self.type_error(p, "Temporal.Duration requires new".into()))
            }
            Native::TemporalDurationFrom => self.duration_from(p, args),
            Native::TemporalDurationCompare => self.duration_compare(p, args),
            Native::TemporalDurationTotal => self.temporal_duration_total(p, this, args),
            Native::TemporalDurationRound => self.temporal_duration_round(p, this, args),
            Native::TemporalDurationValueOf => Err(self.type_error(
                p,
                "Temporal.Duration.prototype.valueOf is not allowed".into(),
            )),
            _ => self.duration_receiver_native(p, native, this, args),
        }
    }

    fn duration_receiver_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::TemporalDurationAbs | Native::TemporalDurationNegated => {
                self.duration_negation(p, native, this)
            }
            Native::TemporalDurationWith => self.duration_with(p, this, args),
            Native::TemporalDurationAdd | Native::TemporalDurationSubtract => {
                self.duration_add_or_subtract(p, native, this, args)
            }
            Native::TemporalDurationToString | Native::TemporalDurationToJSON => {
                self.duration_to_text(p, native, this, args)
            }
            _ => self.duration_getter(p, native, this),
        }
    }

    fn duration_from(&mut self, p: &ResidualProgram, args: &[Value]) -> Result<Value, JsError> {
        let input = args.first().copied().unwrap_or(Value::UNDEFINED);
        let fields = self.duration_record(p, input)?;
        self.validate_duration_fields(p, &fields)?;
        self.make_temporal_duration(p, fields)
    }

    fn duration_negation(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<Value, JsError> {
        let mut fields = self.duration_fields(p, this)?;
        let negate = native == Native::TemporalDurationNegated;
        for field in &mut fields {
            *field = if negate { -*field } else { field.abs() };
            if *field == 0.0 {
                *field = 0.0;
            }
        }
        self.make_temporal_duration(p, fields)
    }

    fn duration_getter(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<Value, JsError> {
        let fields = self.duration_fields(p, this)?;
        if native == Native::TemporalDurationSignGetter {
            let sign = fields
                .iter()
                .find(|value| **value != 0.0)
                .map_or(0.0, |value| value.signum());
            return Ok(Value::number(sign));
        }
        if native == Native::TemporalDurationBlankGetter {
            return Ok(if fields.iter().all(|value| *value == 0.0) {
                Value::TRUE
            } else {
                Value::FALSE
            });
        }
        let index = DURATION_GETTERS
            .iter()
            .position(|getter| *getter == native)
            .unwrap_or_else(|| unreachable!("not a Temporal.Duration native"));
        Ok(Value::number(fields[index]))
    }

    fn duration_with(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let mut fields = self.duration_fields(p, this)?;
        let options = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.is_object_like(options) {
            return Err(self.type_error(p, "Duration.with requires an object".into()));
        }
        let mut present = false;
        for index in DURATION_FIELD_READ_ORDER {
            let atom = self.intern_atom(DURATION_FIELDS[index]);
            let value = self.get_property(p, options, atom)?;
            if value.is_undefined() {
                continue;
            }
            present = true;
            fields[index] = self.to_number(p, value)?;
        }
        if !present {
            return Err(self.type_error(p, "Duration.with requires a duration field".into()));
        }
        self.validate_duration_fields(p, &fields)?;
        self.make_temporal_duration(p, fields)
    }

    fn duration_add_or_subtract(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let left = self.duration_fields(p, this)?;
        let right = self.duration_record(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        self.validate_duration_fields(p, &right)?;
        if left[..DURATION_DAYS_FIELD]
            .iter()
            .chain(right[..DURATION_DAYS_FIELD].iter())
            .any(|value| *value != 0.0)
        {
            return Err(self.range_error(p, "relativeTo required for calendar units".into()));
        }
        let fields =
            balance_duration_time(&left, &right, native == Native::TemporalDurationSubtract);
        self.validate_duration_fields(p, &fields)?;
        self.make_temporal_duration(p, fields)
    }

    fn duration_compare(&mut self, p: &ResidualProgram, args: &[Value]) -> Result<Value, JsError> {
        let options = args
            .get(COMPARE_OPTIONS_ARG_INDEX)
            .copied()
            .unwrap_or(Value::UNDEFINED);
        let left = self.duration_record(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let right = self.duration_record(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
        if !options.is_undefined() && !self.is_object_like(options) {
            return Err(self.type_error(p, "Duration.compare options must be an object".into()));
        }
        let relative_to = if self.is_object_like(options) {
            let atom = self.intern_atom("relativeTo");
            self.get_property(p, options, atom)?
        } else {
            Value::UNDEFINED
        };
        self.validate_duration_fields(p, &left)?;
        self.validate_duration_fields(p, &right)?;
        let relative_date = if relative_to.is_undefined() {
            None
        } else {
            Some(self.temporal_relative_date(p, relative_to)?)
        };
        if left == right {
            return Ok(Value::number(0.0));
        }
        let ordering = self.duration_compare_ordering(p, &left, &right, relative_date.as_ref())?;
        Ok(Value::number(f64::from(ordering as i8)))
    }

    fn duration_compare_ordering(
        &mut self,
        p: &ResidualProgram,
        left: &[f64; TEMPORAL_DURATION_FIELDS],
        right: &[f64; TEMPORAL_DURATION_FIELDS],
        relative_date: Option<&TemporalRelativeDate>,
    ) -> Result<std::cmp::Ordering, JsError> {
        let has_calendar_units = left[..DURATION_DAYS_FIELD]
            .iter()
            .chain(right[..DURATION_DAYS_FIELD].iter())
            .any(|value| *value != 0.0);
        let has_date_units = left[..DURATION_HOURS_FIELD]
            .iter()
            .chain(right[..DURATION_HOURS_FIELD].iter())
            .any(|value| *value != 0.0);
        if has_calendar_units && relative_date.is_none() {
            return Err(
                self.range_error(p, "relativeTo is required to compare calendar units".into())
            );
        }
        Ok(
            if let Some(date) = relative_date.filter(|_| has_date_units) {
                let left = self.relative_duration_nanoseconds(p, date, left)?;
                let right = self.relative_duration_nanoseconds(p, date, right)?;
                left.cmp(&right)
            } else {
                self.duration_time_nanos(left)
                    .cmp(&self.duration_time_nanos(right))
            },
        )
    }

    fn duration_to_text(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let fields = self.duration_fields(p, this)?;
        let text = if native == Native::TemporalDurationToString {
            self.temporal_duration_to_string(p, &fields, args)?
        } else {
            format_duration(&fields)
        };
        Ok(self.allocate_string(JsString::from_str(&text)))
    }

    pub(super) fn temporal_duration_to_locale_string(
        &mut self,
        p: &ResidualProgram,
        duration: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        // Runs without observing the global `Intl`, so its group may still be lazy.
        self.ensure_intl_intrinsics(p)?;
        let constructor = self
            .realm
            .intrinsics
            .intl_duration_format_constructors
            .get(&self.core.realm.globals)
            .copied()
            .ok_or_else(|| JsError("Intl.DurationFormat intrinsic is not installed".into()))?;
        let formatter = self.intl_duration_format_construct(p, args, constructor)?;
        self.intl_duration_format_native(
            p,
            Native::IntlDurationFormatFormat,
            formatter,
            &[duration],
        )
    }
}
