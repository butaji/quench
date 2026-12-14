use super::*;

#[quench_macros::ext(TemporalZonedDateTimeOptionsVm)]
impl Vm {
    fn temporal_zoned_date_time_compare_record(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<ZonedDateTimeRecord, JsError> {
        if self.heap_reads().is_string(value) {
            let text = self.to_string(p, value)?;
            crate::temporal_plain_date_time_conversion::validate_annotations(self, p, &text)?;
            let parsed = parse_zoned_date_time_string(&text)
                .ok_or_else(|| self.range_error(p, "Invalid ZonedDateTime".into()))?;
            return resolve_zoned_date_time_string(parsed, "reject", "compatible")
                .ok_or_else(|| self.range_error(p, "Invalid ZonedDateTime".into()));
        }
        self.temporal_zoned_date_time_record(p, value, Value::UNDEFINED)
    }

    fn temporal_zoned_date_time_record(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        options: Value,
    ) -> Result<ZonedDateTimeRecord, JsError> {
        if self.heap_reads().object_record(value).is_some()
            || self.heap_reads().is_function_value(value)
        {
            return self.temporal_zoned_date_time_property_bag(p, value, options);
        }
        match self.heap_reads().get(value) {
            Some(Cell::TemporalZonedDateTime {
                instant, calendar, ..
            }) => {
                let record = ZonedDateTimeRecord {
                    epoch_nanoseconds: instant.epoch_nanoseconds,
                    time_zone: instant.time_zone.clone(),
                    calendar: calendar.to_string(),
                };
                self.temporal_zoned_date_time_options(p, options)?;
                Ok(record)
            }
            _ if self.heap_reads().is_string(value) => {
                let text = self.to_string(p, value)?;
                crate::temporal_plain_date_time_conversion::validate_annotations(self, p, &text)?;
                let parsed = parse_zoned_date_time_string(&text)
                    .ok_or_else(|| self.range_error(p, "Invalid ZonedDateTime".into()))?;
                let options = self.temporal_zoned_date_time_options(p, options)?;
                resolve_zoned_date_time_string(parsed, &options.offset, &options.disambiguation)
                    .ok_or_else(|| self.range_error(p, "Invalid ZonedDateTime".into()))
            }
            Some(Cell::Proxy { .. }) => {
                self.temporal_zoned_date_time_property_bag(p, value, options)
            }
            _ => Err(self.type_error(p, "Invalid ZonedDateTime value".into())),
        }
    }

    fn temporal_zoned_date_time_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<ZonedDateTimeOptions, JsError> {
        if options.is_undefined() {
            return Ok(ZonedDateTimeOptions::default());
        }
        if !self.is_object_like(options) {
            return Err(self.type_error(p, "Invalid options".into()));
        }
        Ok(ZonedDateTimeOptions {
            disambiguation: self.temporal_zoned_date_time_option(
                p,
                options,
                "disambiguation",
                "compatible",
                &DISAMBIGUATION_OPTIONS,
            )?,
            offset: self.temporal_zoned_date_time_option(
                p,
                options,
                "offset",
                "reject",
                &OFFSET_OPTIONS,
            )?,
            overflow: self.temporal_zoned_date_time_option(
                p,
                options,
                "overflow",
                "constrain",
                &OVERFLOW_OPTIONS,
            )?,
        })
    }

    fn temporal_zoned_date_time_option(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        name: &str,
        default: &str,
        allowed: &[&str],
    ) -> Result<String, JsError> {
        let atom = self.intern_atom(name);
        let value = self.get_property(p, options, atom)?;
        if value.is_undefined() {
            return Ok(default.to_owned());
        }
        let value = self.to_string(p, value)?;
        if !allowed.contains(&value.as_str()) {
            return Err(self.range_error(p, "Invalid Temporal option".into()));
        }
        Ok(value)
    }
}
