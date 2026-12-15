use super::*;
use quench_temporal::Overflow;
use crate::temporal_difference_options::get_option;

#[quench_macros::ext(TemporalZonedDateTimeWithFieldsVm)]
impl Vm {
    /// The fields a ZonedDateTime.with partial object supplies, in the order of the field names.
    fn zoned_with_partial_fields(
        &mut self,
        p: &ResidualProgram,
        partial: Value,
        calendar: &str,
    ) -> Result<Vec<(&'static str, ZonedFieldValue)>, JsError> {
        self.check_with_partial_object(p, partial)?;
        let mut supplied = Vec::with_capacity(ZONED_WITH_FIELD_NAMES.len());
        for name in ZONED_WITH_FIELD_NAMES.into_iter().filter(|name| {
            !matches!(*name, "era" | "eraYear") || quench_intl::calendar_uses_eras(calendar)
        }) {
            let value = self.read_with_field(p, partial, name)?;
            supplied.push((name, value));
        }
        Ok(supplied)
    }

    /// Rejects a ZonedDateTime.with partial object that is not a plain object of fields, or that
    /// carries a calendar or time zone.
    fn check_with_partial_object(
        &mut self,
        p: &ResidualProgram,
        partial: Value,
    ) -> Result<(), JsError> {
        let is_plain_time = self
            .heap_reads()
            .object_record(partial)
            .is_some_and(|object| object.proto() == self.proto.temporal_plain_time);
        if !self.is_object_like(partial)
            || self.heap_reads().array(partial).is_some()
            || is_plain_time
            || matches!(
                self.heap_reads().get(partial),
                Some(
                    Cell::TemporalPlainDate { .. }
                        | Cell::TemporalPlainDateTime { .. }
                        | Cell::TemporalPlainMonthDay { .. }
                        | Cell::TemporalPlainYearMonth { .. }
                        | Cell::TemporalZonedDateTime { .. }
                )
            )
        {
            return Err(self.type_error(p, "Invalid date-time-like".into()));
        }
        let key = self.intern_atom("calendar");
        if !self.get_property(p, partial, key)?.is_undefined() {
            return Err(self.type_error(p, "Invalid calendar".into()));
        }
        let key = self.intern_atom("timeZone");
        if !self.get_property(p, partial, key)?.is_undefined() {
            return Err(self.type_error(p, "Invalid time zone".into()));
        }
        Ok(())
    }

    /// One field of a ZonedDateTime.with partial object: undefined, a string for the text
    /// fields, or a number.
    fn read_with_field(
        &mut self,
        p: &ResidualProgram,
        partial: Value,
        name: &str,
    ) -> Result<ZonedFieldValue, JsError> {
        let key = self.intern_atom(name);
        let value = self.get_property(p, partial, key)?;
        if value.is_undefined() {
            return Ok(ZonedFieldValue::Undefined);
        }
        if matches!(name, "monthCode" | "offset" | "era") {
            if name == "offset"
                && !self.heap_reads().is_string(value)
                && self.heap_reads().object_record(value).is_none()
            {
                return Err(self.type_error(p, "Invalid offset".into()));
            }
            return Ok(ZonedFieldValue::String(self.to_string(p, value)?));
        }
        Ok(ZonedFieldValue::Number(self.to_number(p, value)?))
    }

    fn zoned_with_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<ZonedWithOptions, JsError> {
        let primitive = !options.is_undefined() && !self.is_object_like(options);
        let disambiguation = self.read_zoned_with_option(
            p,
            (options, primitive),
            "disambiguation",
            &DISAMBIGUATION_OPTIONS,
            "compatible",
        )?;
        let offset_mode = self.read_zoned_with_option(
            p,
            (options, primitive),
            "offset",
            &OFFSET_OPTIONS,
            "prefer",
        )?;
        let overflow = if options.is_undefined() || primitive {
            Overflow::Constrain
        } else {
            get_option(self, p, options, "overflow")?.unwrap_or(Overflow::Constrain)
        };
        Ok(ZonedWithOptions {
            disambiguation,
            offset_mode,
            overflow,
            primitive,
        })
    }

    /// One string option of ZonedDateTime.with: the default when absent, else an allowed value.
    fn read_zoned_with_option(
        &mut self,
        p: &ResidualProgram,
        (options, primitive): (Value, bool),
        name: &str,
        allowed: &[&str],
        default: &str,
    ) -> Result<String, JsError> {
        if options.is_undefined() || primitive {
            return Ok(default.to_owned());
        }
        let key = self.intern_atom(name);
        let value = self.get_property(p, options, key)?;
        if value.is_undefined() {
            return Ok(default.to_owned());
        }
        let value = self.to_string(p, value)?;
        if !allowed.contains(&value.as_str()) {
            return Err(self.range_error(p, "Invalid Temporal option".into()));
        }
        Ok(value)
    }

    /// The PlainDate that the date fields of a ZonedDateTime.with produce.
    fn zoned_with_date(
        &mut self,
        p: &ResidualProgram,
        supplied: &[(&str, ZonedFieldValue)],
        (year, month, day): (i32, i32, i32),
        calendar: &str,
        overflow: Overflow,
    ) -> Result<Value, JsError> {
        let base_date = self.allocate_cell(Cell::TemporalPlainDate {
            object: Box::new(Self::empty_object(self.proto.temporal_plain_date)),
            year,
            month: month as u32,
            day: day as u32,
            calendar: Box::new(calendar.to_owned()),
        });
        let changes = self.set_date_changes(supplied)?;
        let internal_options = self.object();
        let overflow_key = self.intern_atom("overflow");
        let overflow_value = self.allocate_string(overflow.name().into());
        self.set_property(internal_options, overflow_key, overflow_value)?;
        match changes {
            Some(changes) => {
                self.temporal_plain_date_with(p, base_date, &[changes, internal_options])
            }
            None => Ok(base_date),
        }
    }

    /// The changes object of the date fields that the partial object supplies, or `None` when it
    /// supplies none.
    fn set_date_changes(
        &mut self,
        supplied: &[(&str, ZonedFieldValue)],
    ) -> Result<Option<Value>, JsError> {
        let changes = self.object();
        let mut has_date_change = false;
        for (name, value) in supplied {
            if matches!(
                *name,
                "year" | "month" | "monthCode" | "day" | "era" | "eraYear"
            ) && !matches!(value, ZonedFieldValue::Undefined)
            {
                let key = self.intern_atom(name);
                let value = match value {
                    ZonedFieldValue::Number(value) => Value::number(*value),
                    ZonedFieldValue::String(value) => self.allocate_string(value.clone().into()),
                    ZonedFieldValue::Undefined => Value::UNDEFINED,
                };
                self.set_property(changes, key, value)?;
                has_date_change = true;
            }
        }
        Ok(has_date_change.then_some(changes))
    }

    /// The time fields of a ZonedDateTime.with, clamped or rejected by the overflow option.
    fn zoned_with_time(
        &mut self,
        p: &ResidualProgram,
        supplied: &[(&str, ZonedFieldValue)],
        mut time: [i32; ZONED_TIME_FIELD_COUNT],
        overflow: Overflow,
    ) -> Result<[i32; ZONED_TIME_FIELD_COUNT], JsError> {
        for (name, value) in supplied {
            let Some(index) = ZONED_WITH_TIME_FIELD_NAMES
                .iter()
                .position(|field| field == name)
            else {
                continue;
            };
            let ZonedFieldValue::Number(number) = value else {
                continue;
            };
            if !number.is_finite() {
                return Err(self.range_error(p, "Invalid time".into()));
            }
            let limit = ZONED_DATE_TIME_TIME_FIELD_LIMITS[index];
            let integer = number.trunc() as i32;
            time[index] = if overflow == Overflow::Constrain {
                integer.clamp(0, limit)
            } else if integer < 0 || integer > limit {
                return Err(self.range_error(p, "Invalid time".into()));
            } else {
                integer
            };
        }
        Ok(time)
    }

    /// The offset that a ZonedDateTime.with object supplies, parsed, or `None` when it has none.
    fn supplied_offset(
        &mut self,
        p: &ResidualProgram,
        supplied: &[(&str, ZonedFieldValue)],
    ) -> Result<Option<i128>, JsError> {
        supplied
            .iter()
            .find_map(|(name, value)| match (name, value) {
                (&"offset", ZonedFieldValue::String(value)) => Some(value),
                _ => None,
            })
            .map(|value| {
                parse_offset_nanoseconds(value)
                    .ok_or_else(|| self.range_error(p, "Invalid offset".into()))
            })
            .transpose()
    }

    /// The epoch nanoseconds of a ZonedDateTime.with local date-time, resolved with its offset.
    fn zoned_with_epoch(
        &mut self,
        p: &ResidualProgram,
        supplied: &[(&str, ZonedFieldValue)],
        date: crate::temporal_date::IsoDate,
        time: [u32; ZONED_TIME_FIELD_COUNT],
        receiver: &ZonedDateTimeRecord,
        options: &ZonedWithOptions,
    ) -> Result<i128, JsError> {
        let offset = self.supplied_offset(p, supplied)?;
        let offset = offset.or_else(|| {
            (options.offset_mode != "ignore")
                .then(|| {
                    timezone_offset_nanoseconds(&receiver.time_zone, receiver.epoch_nanoseconds)
                })
                .flatten()
        });
        let local_epoch = local_epoch_from_iso_fields(date, time);
        resolve_zoned_local_epoch(
            date,
            time,
            &receiver.time_zone,
            local_epoch,
            offset,
            false,
            false,
            &options.offset_mode,
            &options.disambiguation,
        )
        .ok_or_else(|| self.range_error(p, "Invalid ZonedDateTime".into()))
    }
}
