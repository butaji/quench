use super::*;

/// The options of `Duration.prototype.round` once read and validated.
pub(super) struct DurationRoundOptions {
    smallest: Option<usize>,
    largest: Option<usize>,
    increment: i128,
    mode: String,
    relative_to: Option<TemporalRelativeDate>,
    explicit_unit: bool,
    explicit_smallest_unit: bool,
}

/// The option values as the caller wrote them, before unit names are parsed.
struct RawRoundOptions {
    largest_text: Option<String>,
    smallest_text: Option<String>,
    relative_to: Option<TemporalRelativeDate>,
    increment: f64,
    mode: String,
}

#[quench_macros::ext(TemporalDurationRoundVm)]
impl Vm {
    pub(super) fn temporal_duration_round(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let fields = self.duration_fields(p, this)?;
        let options = args.first().copied().unwrap_or(Value::UNDEFINED);
        let round = self.duration_round_options(p, options)?;
        let smallest = round
            .smallest
            .ok_or_else(|| self.range_error(p, "smallestUnit is required".into()))?;
        if !round.explicit_unit {
            return Err(self.range_error(p, "largestUnit or smallestUnit is required".into()));
        }
        let largest = round_largest_unit(&fields, round.largest, smallest);
        self.validate_round_units(
            p,
            &fields,
            largest,
            smallest,
            round.increment,
            round.relative_to.as_ref(),
        )?;
        self.round_duration_units(p, fields, largest, smallest, round)
    }

    /// Rounds a duration by its units: through the calendar path when a unit needs `relativeTo`.
    fn round_duration_units(
        &mut self,
        p: &ResidualProgram,
        fields: [f64; TEMPORAL_DURATION_FIELDS],
        largest: usize,
        smallest: usize,
        round: DurationRoundOptions,
    ) -> Result<Value, JsError> {
        let increment = round.increment;
        let zoned = round
            .relative_to
            .as_ref()
            .is_some_and(|relative| relative.zoned.is_some());
        let needs_calendar = needs_calendar_units(largest, smallest, &fields);
        if needs_calendar && round.relative_to.is_none() {
            return Err(self.range_error(p, "relativeTo required for calendar units".into()));
        }
        let uses_relative = needs_calendar
            || needs_zoned_day_rounding(largest, smallest, zoned)
            || fields[DURATION_DAYS_FIELD] != 0.0 && zoned;
        if uses_relative && let Some(relative_date) = round.relative_to {
            return self.temporal_duration_round_relative_date(
                p,
                fields,
                largest,
                smallest,
                increment,
                &round.mode,
                relative_date,
                round.explicit_smallest_unit,
            );
        }
        self.round_time_fields(p, &fields, largest, smallest, increment, &round.mode)
    }

    /// The range and calendar checks on the units and `relativeTo` before rounding.
    fn validate_round_units(
        &mut self,
        p: &ResidualProgram,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
        largest: usize,
        smallest: usize,
        increment: i128,
        relative_to: Option<&TemporalRelativeDate>,
    ) -> Result<(), JsError> {
        if largest > smallest {
            return Err(self.range_error(
                p,
                "largestUnit must not be smaller than smallestUnit".into(),
            ));
        }
        if largest < smallest && smallest <= DURATION_DAYS_FIELD && increment > 1 {
            return Err(self.range_error(
                p,
                "Cannot round to an increment while balancing calendar units".into(),
            ));
        }
        if largest == DURATION_DAYS_FIELD
            && let Some(zoned) = relative_to.and_then(|relative| relative.zoned.as_ref())
        {
            self.validate_zoned_relative_next_day(p, zoned)?;
        }
        if relative_to
            .is_some_and(|relative| self.relative_duration_is_out_of_range(relative, fields))
        {
            return Err(self.range_error(p, "Invalid relativeTo range".into()));
        }
        Ok(())
    }

    /// Rounds a duration that needs no calendar arithmetic, to the nanosecond quantum of `smallest`.
    fn round_time_fields(
        &mut self,
        p: &ResidualProgram,
        fields: &[f64; TEMPORAL_DURATION_FIELDS],
        largest: usize,
        smallest: usize,
        increment: i128,
        mode: &str,
    ) -> Result<Value, JsError> {
        let nanos = self.duration_time_nanos(fields);
        let quantum = DURATION_TIME_NANOSECOND_SCALES[smallest - DURATION_DAYS_FIELD] * increment;
        let rounded_units = round_duration_integer(nanos, quantum, mode);
        let mut remainder = (rounded_units * quantum).unsigned_abs();
        let mut result = [0.0; TEMPORAL_DURATION_FIELDS];
        let sign = rounded_units.signum();
        for unit in largest.max(DURATION_DAYS_FIELD)..=smallest {
            let scale = DURATION_TIME_NANOSECOND_SCALES[unit - DURATION_DAYS_FIELD] as u128;
            let component = remainder / scale;
            result[unit] = component as f64 * sign as f64;
            remainder %= scale;
        }
        normalize_zero_fields(&mut result);
        self.validate_duration_fields(p, &result)?;
        self.make_temporal_duration(p, result)
    }

    pub(super) fn duration_round_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<DurationRoundOptions, JsError> {
        let is_string = self.heap_reads().is_string(options);
        if !is_string && !self.is_object_like(options) {
            return Err(self.type_error(p, "Options must be an object or string".into()));
        }
        let raw = if is_string {
            self.string_round_options(p, options)?
        } else {
            self.object_round_options(p, options)?
        };
        let largest = match raw.largest_text.as_deref() {
            Some("auto") | None => None,
            Some(text) => Some(
                parse_duration_unit(text)
                    .ok_or_else(|| self.range_error(p, "Invalid largestUnit".into()))?,
            ),
        };
        let explicit_unit = raw.smallest_text.is_some() || raw.largest_text.is_some();
        let explicit_smallest_unit = raw.smallest_text.is_some();
        let smallest = self.round_smallest_unit(p, raw.smallest_text.as_deref(), largest)?;
        self.validate_round_increment(p, raw.increment, smallest)?;
        if !DURATION_ROUNDING_MODE_NAMES.contains(&raw.mode.as_str()) {
            return Err(self.range_error(p, "Invalid roundingMode".into()));
        }
        Ok(DurationRoundOptions {
            smallest,
            largest,
            increment: raw.increment as i128,
            mode: raw.mode,
            relative_to: raw.relative_to,
            explicit_unit,
            explicit_smallest_unit,
        })
    }

    /// A string argument names the smallest unit and leaves every other option at its default.
    fn string_round_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<RawRoundOptions, JsError> {
        Ok(RawRoundOptions {
            smallest_text: Some(self.to_string(p, options)?),
            largest_text: None,
            relative_to: None,
            increment: 1.0,
            mode: "halfExpand".to_owned(),
        })
    }

    fn object_round_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<RawRoundOptions, JsError> {
        let largest_atom = self.intern_atom("largestUnit");
        let largest = self.get_property(p, options, largest_atom)?;
        let largest_text = if largest.is_undefined() {
            None
        } else {
            Some(self.to_string(p, largest)?)
        };
        let relative_to = self.read_round_relative(p, options)?;
        let (increment, mode) = self.read_round_increment_and_mode(p, options)?;
        let smallest_atom = self.intern_atom("smallestUnit");
        let smallest = self.get_property(p, options, smallest_atom)?;
        let smallest_text = if smallest.is_undefined() {
            None
        } else {
            Some(self.to_string(p, smallest)?)
        };
        Ok(RawRoundOptions {
            smallest_text,
            largest_text,
            relative_to,
            increment,
            mode,
        })
    }

    fn read_round_relative(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<Option<TemporalRelativeDate>, JsError> {
        let relative_atom = self.intern_atom("relativeTo");
        let relative = self.get_property(p, options, relative_atom)?;
        if relative.is_undefined() {
            return Ok(None);
        }
        Ok(Some(self.temporal_relative_date(p, relative)?))
    }

    fn read_round_increment_and_mode(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<(f64, String), JsError> {
        let increment_atom = self.intern_atom("roundingIncrement");
        let increment = self.get_property(p, options, increment_atom)?;
        let increment = if increment.is_undefined() {
            1.0
        } else {
            self.to_number(p, increment)?.trunc()
        };
        let mode_atom = self.intern_atom("roundingMode");
        let mode = self.get_property(p, options, mode_atom)?;
        let mode = if mode.is_undefined() {
            "halfExpand".to_owned()
        } else {
            self.to_string(p, mode)?
        };
        Ok((increment, mode))
    }

    fn round_smallest_unit(
        &mut self,
        p: &ResidualProgram,
        smallest_text: Option<&str>,
        largest: Option<usize>,
    ) -> Result<Option<usize>, JsError> {
        if let Some(text) = smallest_text {
            return Ok(Some(parse_duration_unit(text).ok_or_else(|| {
                self.range_error(p, "Invalid smallestUnit".into())
            })?));
        }
        if largest.is_some_and(|index| index <= DURATION_WEEKS_FIELD) {
            return Ok(largest);
        }
        Ok(Some(DURATION_NANOSECONDS_FIELD))
    }

    fn validate_round_increment(
        &mut self,
        p: &ResidualProgram,
        increment: f64,
        smallest: Option<usize>,
    ) -> Result<(), JsError> {
        if !increment.is_finite()
            || increment <= 0.0
            || increment > DURATION_ROUNDING_INCREMENT_LIMIT
        {
            return Err(self.range_error(p, "Invalid roundingIncrement".into()));
        }
        if let Some(index) = smallest.filter(|index| *index >= DURATION_HOURS_FIELD) {
            let maximum = DURATION_ROUNDING_INCREMENT_LIMITS[index - DURATION_HOURS_FIELD];
            if increment >= maximum || maximum % increment != 0.0 {
                return Err(self.range_error(p, "Invalid roundingIncrement".into()));
            }
        }
        Ok(())
    }
}

/// Whether a rounding needs calendar arithmetic: a calendar unit is involved.
fn needs_calendar_units(
    largest: usize,
    smallest: usize,
    fields: &[f64; TEMPORAL_DURATION_FIELDS],
) -> bool {
    smallest < DURATION_DAYS_FIELD
        || largest < DURATION_DAYS_FIELD
        || fields[..DURATION_DAYS_FIELD]
            .iter()
            .any(|value| *value != 0.0)
}

/// Whether a zoned rounding must go by whole days, rather than by time alone.
fn needs_zoned_day_rounding(largest: usize, smallest: usize, zoned: bool) -> bool {
    zoned
        && (smallest == DURATION_DAYS_FIELD
            || largest <= DURATION_DAYS_FIELD && smallest >= DURATION_HOURS_FIELD)
}

/// The largest unit of a rounding: the request's, or else the first nonzero unit capped at `smallest`.
fn round_largest_unit(
    fields: &[f64; TEMPORAL_DURATION_FIELDS],
    largest: Option<usize>,
    smallest: usize,
) -> usize {
    largest.unwrap_or_else(|| {
        (0..TEMPORAL_DURATION_FIELDS)
            .find(|index| fields[*index] != 0.0)
            .unwrap_or(smallest)
            .min(smallest)
    })
}
