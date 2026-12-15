use super::*;
use crate::dispatch::temporal::DurationNative;
use quench_temporal::Arithmetic;

/// The two sign operations on a Duration: `abs` makes every field non-negative, `negated` flips
/// every field.
#[derive(Clone, Copy)]
enum DurationSignOperation {
    Abs,
    Negated,
}

const COMPARE_OPTIONS_ARG_INDEX: usize = 2;

#[quench_macros::ext(TemporalDurationNativeVm)]
impl Vm {
    pub(super) fn temporal_duration_native(
        &mut self,
        p: &ResidualProgram,
        call: DurationNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            DurationNative::TemporalDuration => {
                Err(self.type_error(p, "Temporal.Duration requires new".into()))
            }
            DurationNative::TemporalDurationFrom => self.duration_from(p, args),
            DurationNative::TemporalDurationCompare => self.duration_compare(p, args),
            DurationNative::TemporalDurationAdd => {
                self.duration_add_or_subtract(p, this, args, Arithmetic::Add)
            }
            DurationNative::TemporalDurationSubtract => {
                self.duration_add_or_subtract(p, this, args, Arithmetic::Subtract)
            }
            DurationNative::TemporalDurationWith => self.duration_with(p, this, args),
            DurationNative::TemporalDurationAbs => {
                self.duration_negation(p, this, DurationSignOperation::Abs)
            }
            DurationNative::TemporalDurationNegated => {
                self.duration_negation(p, this, DurationSignOperation::Negated)
            }
            _ => self.temporal_duration_methods(p, call, this, args),
        }
    }

    /// The Duration methods past the constructor and the arithmetic, and the sign and blank getters.
    fn temporal_duration_methods(
        &mut self,
        p: &ResidualProgram,
        call: DurationNative,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            DurationNative::TemporalDurationTotal => self.temporal_duration_total(p, this, args),
            DurationNative::TemporalDurationRound => self.temporal_duration_round(p, this, args),
            DurationNative::TemporalDurationToString => self.duration_to_string(p, this, args),
            DurationNative::TemporalDurationToJSON => self.duration_to_json(p, this),
            DurationNative::TemporalDurationValueOf => Err(self.type_error(
                p,
                "Temporal.Duration.prototype.valueOf is not allowed".into(),
            )),
            DurationNative::TemporalDurationSignGetter => self.duration_sign_getter(p, this),
            DurationNative::TemporalDurationBlankGetter => self.duration_blank_getter(p, this),
            _ => self.temporal_duration_date_getters(p, call, this),
        }
    }

    /// The Duration's date field getters, from years through days.
    fn temporal_duration_date_getters(
        &mut self,
        p: &ResidualProgram,
        call: DurationNative,
        this: Value,
    ) -> Result<Value, JsError> {
        match call {
            DurationNative::TemporalDurationYearsGetter => {
                self.duration_field_getter(p, this, DURATION_YEARS_FIELD)
            }
            DurationNative::TemporalDurationMonthsGetter => {
                self.duration_field_getter(p, this, DURATION_MONTHS_FIELD)
            }
            DurationNative::TemporalDurationWeeksGetter => {
                self.duration_field_getter(p, this, DURATION_WEEKS_FIELD)
            }
            DurationNative::TemporalDurationDaysGetter => {
                self.duration_field_getter(p, this, DURATION_DAYS_FIELD)
            }
            _ => self.temporal_duration_time_getters(p, call, this),
        }
    }

    /// The Duration's time field getters, from hours through nanoseconds.
    fn temporal_duration_time_getters(
        &mut self,
        p: &ResidualProgram,
        call: DurationNative,
        this: Value,
    ) -> Result<Value, JsError> {
        match call {
            DurationNative::TemporalDurationHoursGetter => {
                self.duration_field_getter(p, this, DURATION_HOURS_FIELD)
            }
            DurationNative::TemporalDurationMinutesGetter => {
                self.duration_field_getter(p, this, DURATION_MINUTES_FIELD)
            }
            DurationNative::TemporalDurationSecondsGetter => {
                self.duration_field_getter(p, this, DURATION_SECONDS_FIELD)
            }
            DurationNative::TemporalDurationMillisecondsGetter => {
                self.duration_field_getter(p, this, DURATION_MILLISECONDS_FIELD)
            }
            DurationNative::TemporalDurationMicrosecondsGetter => {
                self.duration_field_getter(p, this, DURATION_MICROSECONDS_FIELD)
            }
            DurationNative::TemporalDurationNanosecondsGetter => {
                self.duration_field_getter(p, this, DURATION_NANOSECONDS_FIELD)
            }
            _ => unreachable!("the Duration routes before this one route their natives"),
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
        this: Value,
        operation: DurationSignOperation,
    ) -> Result<Value, JsError> {
        let mut fields = self.duration_fields(p, this)?;
        for field in &mut fields {
            *field = match operation {
                DurationSignOperation::Abs => field.abs(),
                DurationSignOperation::Negated => -*field,
            };
            if *field == 0.0 {
                *field = 0.0;
            }
        }
        self.make_temporal_duration(p, fields)
    }

    fn duration_field_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        index: usize,
    ) -> Result<Value, JsError> {
        let fields = self.duration_fields(p, this)?;
        Ok(Value::number(fields[index]))
    }

    fn duration_sign_getter(&mut self, p: &ResidualProgram, this: Value) -> Result<Value, JsError> {
        let fields = self.duration_fields(p, this)?;
        let sign = fields
            .iter()
            .find(|value| **value != 0.0)
            .map_or(0.0, |value| value.signum());
        Ok(Value::number(sign))
    }

    fn duration_blank_getter(&mut self, p: &ResidualProgram, this: Value) -> Result<Value, JsError> {
        let fields = self.duration_fields(p, this)?;
        Ok(if fields.iter().all(|value| *value == 0.0) {
            Value::TRUE
        } else {
            Value::FALSE
        })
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
        this: Value,
        args: &[Value],
        operation: Arithmetic,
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
        let fields = balance_duration_time(&left, &right, operation);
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

    fn duration_to_string(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let fields = self.duration_fields(p, this)?;
        let text = self.temporal_duration_to_string(p, &fields, args)?;
        Ok(self.allocate_string(JsString::from_text(&text)))
    }

    fn duration_to_json(&mut self, p: &ResidualProgram, this: Value) -> Result<Value, JsError> {
        let fields = self.duration_fields(p, this)?;
        let text = format_duration(&fields);
        Ok(self.allocate_string(JsString::from_text(&text)))
    }

    pub(super) fn temporal_duration_to_locale_string(
        &mut self,
        p: &ResidualProgram,
        duration: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        // Runs without observing the global `Intl`, so its group may still be lazy.
        self.ensure_intl_intrinsics(p)?;
        let constructor = self.realm.intrinsics.intl_required(
            self.realm.globals,
            IntlIntrinsic::DurationFormatConstructor,
            "Intl.DurationFormat",
        )?;
        let formatter = self.intl_duration_format_construct(p, args, constructor)?;
        self.intl_duration_format_format(p, formatter, &[duration])
    }
}
