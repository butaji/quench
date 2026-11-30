use super::*;

/// The position of the calendar argument of `new Temporal.ZonedDateTime`.
const CALENDAR_ARG_INDEX: usize = 2;

#[quench_macros::ext(TemporalZonedDateTimeConstructVm)]
impl Vm {
    pub(super) fn temporal_instant_to_zoned_date_time_iso(
        &mut self,
        p: &ResidualProgram,
        epoch_nanoseconds: i128,
        time_zone_value: Value,
    ) -> Result<Value, JsError> {
        let time_zone = self.temporal_timezone_id(p, time_zone_value)?;
        let constructor = self.temporal_zoned_date_time_intrinsic_constructor(p)?;
        self.make_temporal_zoned_date_time(
            p,
            constructor,
            ZonedDateTimeRecord {
                epoch_nanoseconds,
                time_zone,
                calendar: "iso8601".into(),
            },
        )
    }

    pub(super) fn install_temporal_zoned_date_time(
        &mut self,
        p: &ResidualProgram,
        temporal: Value,
    ) -> Result<(), JsError> {
        let constructor =
            self.native_with_realm(Native::TemporalZonedDateTime, temporal, self.realm.globals);
        self.set_builtin_function_name(constructor, "ZonedDateTime")?;
        let prototype = self.object();
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.set_builtin_named(p, constructor, "from", Native::TemporalZonedDateTimeFrom)?;
        self.set_builtin_named(
            p,
            constructor,
            "compare",
            Native::TemporalZonedDateTimeCompare,
        )?;
        for (name, native) in ZONED_DATE_TIME_GETTERS {
            let getter = self.native_value(native);
            self.set_builtin_function_name(getter, &format!("get {name}"))?;
            let atom = self.intern_atom(name);
            self.set_property_with_attributes(
                prototype,
                atom,
                Value::UNDEFINED,
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessor: true,
                    getter: Some(getter),
                    setter: None,
                },
            )?;
        }
        for (name, native) in ZONED_DATE_TIME_METHODS.iter().copied() {
            self.set_builtin_named(p, prototype, name, native)?;
        }
        if let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::ToStringTag) {
            let tag = self
                .allocate_string("Temporal.ZonedDateTime".into());
            self.set_symbol_property(prototype, symbol, tag)?;
            self.set_property_attributes(
                prototype,
                PropertyKey::symbol(symbol),
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            );
        }
        self.set_builtin_value_named(temporal, "ZonedDateTime", constructor)
    }

    pub(super) fn temporal_zoned_date_time_construct(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let epoch = match args.first().copied().unwrap_or(Value::UNDEFINED) {
            value if matches!(self.heap_reads().get(value), Some(Cell::BigInt(_))) => {
                let Some(Cell::BigInt(text)) = self.heap_reads().get(value) else {
                    unreachable!()
                };
                i128::try_from(&text.to_num())
                    .map_err(|_| self.range_error(p, "Invalid epochNanoseconds".into()))?
            }
            value if value.as_bool().is_some() => i128::from(value.as_bool().unwrap_or(false)),
            _ => return Err(self.type_error(p, "Invalid epochNanoseconds".into())),
        };
        if epoch.unsigned_abs() > MAX_EPOCH_NANOSECONDS as u128 {
            return Err(self.range_error(p, "Invalid epochNanoseconds".into()));
        }
        let timezone_value = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        if self.is_string(timezone_value) {
            let timezone = self.to_string(p, timezone_value)?;
            if time_zone_from_datetime_identifier(&timezone).is_some() {
                return Err(self.range_error(p, "Invalid time zone".into()));
            }
        }
        let timezone = self.temporal_timezone_id(p, timezone_value)?;
        let calendar_value = args.get(CALENDAR_ARG_INDEX).copied().unwrap_or(Value::UNDEFINED);
        let calendar = if calendar_value.is_undefined() {
            "iso8601".to_owned()
        } else if self.heap_reads().is_string(calendar_value) {
            let text = self.to_string(p, calendar_value)?;
            crate::temporal_date_parse::parse_calendar_identifier_name(&text)
                .ok_or_else(|| self.range_error(p, "Invalid calendar".into()))?
        } else {
            return Err(self.type_error(p, "Invalid calendar".into()));
        };
        let prototype = self.constructor_prototype_value(p, new_target)?;
        let prototype = if self.is_object_like(prototype) {
            prototype
        } else {
            self.object_proto
        };
        Ok(self.allocate_cell(Cell::TemporalZonedDateTime {
            object: Box::new(Self::empty_object(prototype)),
            instant: Box::new(quench_runtime::library_surface::ZonedInstant {
                epoch_nanoseconds: epoch,
                time_zone: timezone,
            }),
            calendar: Box::new(calendar),
        }))
    }

    pub(super) fn temporal_timezone_id(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<String, JsError> {
        if let Some(Cell::TemporalZonedDateTime { instant, .. }) = self.heap_reads().get(value) {
            return Ok(instant.time_zone.clone());
        }
        let Some(_) = self.heap_reads().string(value) else {
            return Err(self.type_error(p, "Invalid time zone".into()));
        };
        let text = self.to_string(p, value)?;
        if text.eq_ignore_ascii_case("utc") {
            return Ok("UTC".into());
        }
        if text.starts_with(['+', '-']) {
            if !valid_time_zone_offset(&text) {
                return Err(self.range_error(p, "Invalid time zone".into()));
            }
            let seconds = quench_temporal::offset_seconds(&text);
            let sign = if seconds < 0 { '-' } else { '+' };
            let seconds = seconds.unsigned_abs();
            let hours = seconds / SECONDS_PER_HOUR as u32;
            let minutes = seconds / SECONDS_PER_MINUTE as u32 % SECONDS_PER_MINUTE as u32;
            return Ok(format!("{sign}{hours:02}:{minutes:02}"));
        }
        if let Some(identifier) = time_zone_from_datetime_identifier(&text) {
            return Ok(identifier);
        }
        canonical_time_zone(&text).ok_or_else(|| self.range_error(p, "Invalid time zone".into()))
    }

    /// The epoch, time zone, and calendar of a ZonedDateTime receiver.
    fn zoned_receiver(&mut self, p: &ResidualProgram, this: Value) -> Result<ZonedDateTimeRecord, JsError> {
        let Some(Cell::TemporalZonedDateTime { instant, calendar, .. }) = self.heap_reads().get(this) else {
            return Err(self.type_error(
                p,
                "Temporal.ZonedDateTime method called on incompatible receiver".into(),
            ));
        };
        Ok(ZonedDateTimeRecord {
            epoch_nanoseconds: instant.epoch_nanoseconds,
            time_zone: instant.time_zone.clone(),
            calendar: calendar.to_string(),
        })
    }

    fn temporal_zoned_date_time_intrinsic_constructor(
        &mut self,
        p: &ResidualProgram,
    ) -> Result<Value, JsError> {
        let temporal_atom = self.intern_atom("Temporal");
        let temporal = self.get_property(p, self.realm.globals, temporal_atom)?;
        let constructor_atom = self.intern_atom("ZonedDateTime");
        self.get_property(p, temporal, constructor_atom)
    }

    pub(super) fn make_temporal_zoned_date_time(
        &mut self,
        p: &ResidualProgram,
        new_target: Value,
        record: ZonedDateTimeRecord,
    ) -> Result<Value, JsError> {
        if record.epoch_nanoseconds.unsigned_abs() > MAX_EPOCH_NANOSECONDS as u128 {
            return Err(self.range_error(p, "Invalid epochNanoseconds".into()));
        }
        let prototype = self.constructor_prototype_value(p, new_target)?;
        let prototype = if self.is_object_like(prototype) {
            prototype
        } else {
            self.object_proto
        };
        Ok(self.allocate_cell(Cell::TemporalZonedDateTime {
            object: Box::new(Self::empty_object(prototype)),
            instant: Box::new(quench_runtime::library_surface::ZonedInstant {
                epoch_nanoseconds: record.epoch_nanoseconds,
                time_zone: record.time_zone,
            }),
            calendar: Box::new(record.calendar),
        }))
    }
}

