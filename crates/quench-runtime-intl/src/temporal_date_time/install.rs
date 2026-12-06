use super::*;

const DATE_TIME_GETTERS: [(&str, Native); 22] = [
    ("calendarId", Native::TemporalPlainDateTimeCalendarIdGetter),
    ("year", Native::TemporalPlainDateTimeYearGetter),
    ("month", Native::TemporalPlainDateTimeMonthGetter),
    ("monthCode", Native::TemporalPlainDateTimeMonthCodeGetter),
    ("day", Native::TemporalPlainDateTimeDayGetter),
    ("era", Native::TemporalPlainDateTimeEraGetter),
    ("eraYear", Native::TemporalPlainDateTimeEraYearGetter),
    ("dayOfWeek", Native::TemporalPlainDateTimeDayOfWeekGetter),
    ("dayOfYear", Native::TemporalPlainDateTimeDayOfYearGetter),
    ("weekOfYear", Native::TemporalPlainDateTimeWeekOfYearGetter),
    ("yearOfWeek", Native::TemporalPlainDateTimeYearOfWeekGetter),
    ("daysInWeek", Native::TemporalPlainDateTimeDaysInWeekGetter),
    (
        "daysInMonth",
        Native::TemporalPlainDateTimeDaysInMonthGetter,
    ),
    ("daysInYear", Native::TemporalPlainDateTimeDaysInYearGetter),
    (
        "monthsInYear",
        Native::TemporalPlainDateTimeMonthsInYearGetter,
    ),
    ("inLeapYear", Native::TemporalPlainDateTimeInLeapYearGetter),
    ("hour", Native::TemporalPlainDateTimeHourGetter),
    ("minute", Native::TemporalPlainDateTimeMinuteGetter),
    ("second", Native::TemporalPlainDateTimeSecondGetter),
    (
        "millisecond",
        Native::TemporalPlainDateTimeMillisecondGetter,
    ),
    (
        "microsecond",
        Native::TemporalPlainDateTimeMicrosecondGetter,
    ),
    ("nanosecond", Native::TemporalPlainDateTimeNanosecondGetter),
];

#[quench_macros::ext(TemporalDateTimeInstallVm)]
impl Vm {
    pub(crate) fn install_temporal_plain_date_time(
        &mut self,
        p: &ResidualProgram,
        temporal: Value,
    ) -> Result<(), JsError> {
        let constructor = self.native_with_realm(
            Native::TemporalPlainDateTime,
            temporal,
            self.core.realm.globals,
        );
        self.set_builtin_function_name(constructor, "PlainDateTime")?;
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
        self.set_builtin_named(p, constructor, "from", Native::TemporalPlainDateTimeFrom)?;
        self.set_builtin_named(
            p,
            constructor,
            "compare",
            Native::TemporalPlainDateTimeCompare,
        )?;
        self.install_plain_date_time_methods(p, prototype)?;
        self.install_plain_date_time_getters(prototype)?;
        self.set_builtin_named(p, prototype, "equals", Native::TemporalPlainDateTimeEquals)?;
        self.install_plain_date_time_to_string_tag(prototype)?;
        self.set_builtin_value_named(temporal, "PlainDateTime", constructor)
    }

    fn install_plain_date_time_methods(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
    ) -> Result<(), JsError> {
        for (name, native) in [
            ("add", Native::TemporalPlainDateTimeAdd),
            ("subtract", Native::TemporalPlainDateTimeSubtract),
            ("round", Native::TemporalPlainDateTimeRound),
            ("until", Native::TemporalPlainDateTimeUntil),
            ("since", Native::TemporalPlainDateTimeSince),
            ("toString", Native::TemporalPlainDateTimeToString),
            ("toLocaleString", Native::TemporalToLocaleString),
            ("toJSON", Native::TemporalPlainDateTimeToJSON),
            ("toPlainDate", Native::TemporalPlainDateTimeToPlainDate),
            ("toPlainTime", Native::TemporalPlainDateTimeToPlainTime),
            (
                "toZonedDateTime",
                Native::TemporalPlainDateTimeToZonedDateTime,
            ),
            ("with", Native::TemporalPlainDateTimeWith),
            ("withCalendar", Native::TemporalPlainDateTimeWithCalendar),
            ("withPlainTime", Native::TemporalPlainDateTimeWithPlainTime),
            ("valueOf", Native::TemporalPlainDateTimeValueOf),
        ] {
            self.set_builtin_named(p, prototype, name, native)?;
        }
        Ok(())
    }

    fn install_plain_date_time_getters(&mut self, prototype: Value) -> Result<(), JsError> {
        for (name, native) in DATE_TIME_GETTERS {
            self.install_plain_date_time_getter(prototype, name, native)?;
        }
        Ok(())
    }

    fn install_plain_date_time_getter(
        &mut self,
        prototype: Value,
        name: &str,
        native: Native,
    ) -> Result<(), JsError> {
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

        Ok(())
    }

    fn install_plain_date_time_to_string_tag(&mut self, prototype: Value) -> Result<(), JsError> {
        if let Some(symbol) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
        {
            let value = self.allocate_string("Temporal.PlainDateTime".into());
            self.set_symbol_property(prototype, symbol, value)?;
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
        Ok(())
    }
}
