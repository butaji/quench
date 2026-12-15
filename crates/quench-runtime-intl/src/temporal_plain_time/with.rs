use super::*;
use quench_temporal::Overflow;

#[quench_macros::ext(TemporalPlainTimeWithVm)]
impl Vm {
    pub(super) fn temporal_plain_time_with(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let fields = argument_at(args, 0);
        self.validate_with_fields(p, fields)?;
        let current = self.plain_time_current_fields(p, this)?;
        let replacements = self.plain_time_with_replacements(p, fields)?;
        if replacements.iter().all(|value| value.is_undefined()) {
            return Err(self.type_error(p, "No time fields".into()));
        }
        let overflow = self.plain_date_overflow(p, argument_at(args, 1))?;
        let mut time = [0_i32; PLAIN_TIME_FIELD_COUNT];
        for ((old, replacement), (name, maximum)) in current
            .iter()
            .zip(replacements.iter())
            .zip(PLAIN_TIME_WITH_FIELDS)
        {
            let value = if replacement.is_undefined() {
                *old
            } else {
                *replacement
            };
            let integer = self.plain_date_integer(p, value)?;
            let source_index = PLAIN_TIME_FIELDS
                .iter()
                .position(|field| field == &name)
                .expect("PlainTime with fields map to canonical field slots");
            time[source_index] =
                self.constrain_plain_time_field(p, integer, maximum, overflow)?;
        }
        self.temporal_plain_time_object(time)
    }

    /// The `with` argument must be a plain object without calendar or time zone fields.
    fn validate_with_fields(&mut self, p: &ResidualProgram, fields: Value) -> Result<(), JsError> {
        if !self.is_object_like(fields)
            || self.heap_reads().array(fields).is_some()
            || self.is_temporal_object(fields)
        {
            return Err(self.type_error(p, "Invalid time-like object".into()));
        }
        for name in ["calendar", "timeZone"] {
            let key = self.intern_atom(name);
            if !self.get_property(p, fields, key)?.is_undefined() {
                return Err(self.type_error(p, format!("Invalid {name}")));
            }
        }
        Ok(())
    }

    /// This PlainTime's value of each field `with` can replace.
    fn plain_time_current_fields(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Vec<Value>, JsError> {
        PLAIN_TIME_WITH_FIELDS
            .iter()
            .map(|(name, _)| {
                let key = self.intern_atom(name);
                self.get_property(p, this, key)
            })
            .collect::<Result<Vec<_>, _>>()
    }

    /// The `with` replacement values: each present field as a finite number, else undefined.
    fn plain_time_with_replacements(
        &mut self,
        p: &ResidualProgram,
        fields: Value,
    ) -> Result<Vec<Value>, JsError> {
        PLAIN_TIME_WITH_FIELDS
            .iter()
            .map(|(name, _)| {
                let key = self.intern_atom(name);
                let value = self.get_property(p, fields, key)?;
                if value.is_undefined() {
                    Ok(Value::UNDEFINED)
                } else {
                    let number = self.to_number(p, value)?;
                    if !number.is_finite() {
                        return Err(self.range_error(p, "Invalid time".into()));
                    }
                    Ok(Value::number(number))
                }
            })
            .collect::<Result<Vec<_>, JsError>>()
    }

    /// A `with` field clamped to its range when overflow is constrained, else range-checked.
    fn constrain_plain_time_field(
        &mut self,
        p: &ResidualProgram,
        integer: i32,
        maximum: i32,
        overflow: Overflow,
    ) -> Result<i32, JsError> {
        if overflow == Overflow::Constrain {
            return Ok(integer.clamp(PLAIN_TIME_MINIMUM, maximum));
        }
        if !(PLAIN_TIME_MINIMUM..=maximum).contains(&integer) {
            return Err(self.range_error(p, "Invalid time".into()));
        }
        Ok(integer)
    }

    fn is_temporal_object(&self, value: Value) -> bool {
        self.temporal_plain_time_has_brand(value)
            || matches!(
                self.heap_reads().get(value),
                Some(
                    Cell::TemporalPlainDate { .. }
                        | Cell::TemporalPlainDateTime { .. }
                        | Cell::TemporalPlainMonthDay { .. }
                        | Cell::TemporalPlainYearMonth { .. }
                        | Cell::TemporalZonedDateTime { .. }
                )
            )
    }
}
