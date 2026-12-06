use super::*;

#[quench_macros::ext(TemporalDateInstallVm)]
impl Vm {
    pub(crate) fn install_temporal_plain_date(
        &mut self,
        p: &ResidualProgram,
        temporal: Value,
    ) -> Result<(), JsError> {
        let constructor =
            self.native_with_realm(Native::TemporalPlainDate, temporal, self.core.realm.globals);
        self.set_builtin_function_name(constructor, "PlainDate")?;
        let prototype = self.object();
        self.prototypes.temporal_plain_date_proto = prototype;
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
        for (name, native) in [
            ("from", Native::TemporalPlainDateFrom),
            ("compare", Native::TemporalPlainDateCompare),
        ] {
            self.set_builtin_named(p, constructor, name, native)?;
        }
        self.install_plain_date_getters(prototype)?;
        self.install_plain_date_methods(p, prototype)?;
        self.install_plain_date_to_string_tag(prototype)?;
        self.set_builtin_value_named(temporal, "PlainDate", constructor)
    }

    fn install_plain_date_getters(&mut self, prototype: Value) -> Result<(), JsError> {
        for (name, native) in [
            ("calendarId", Native::TemporalPlainDateCalendarIdGetter),
            ("year", Native::TemporalPlainDateYearGetter),
            ("month", Native::TemporalPlainDateMonthGetter),
            ("monthCode", Native::TemporalPlainDateMonthCodeGetter),
            ("day", Native::TemporalPlainDateDayGetter),
            ("era", Native::TemporalPlainDateEraGetter),
            ("eraYear", Native::TemporalPlainDateEraYearGetter),
            ("dayOfWeek", Native::TemporalPlainDateDayOfWeekGetter),
            ("dayOfYear", Native::TemporalPlainDateDayOfYearGetter),
            ("weekOfYear", Native::TemporalPlainDateWeekOfYearGetter),
            ("yearOfWeek", Native::TemporalPlainDateYearOfWeekGetter),
            ("daysInWeek", Native::TemporalPlainDateDaysInWeekGetter),
            ("daysInMonth", Native::TemporalPlainDateDaysInMonthGetter),
            ("daysInYear", Native::TemporalPlainDateDaysInYearGetter),
            ("monthsInYear", Native::TemporalPlainDateMonthsInYearGetter),
            ("inLeapYear", Native::TemporalPlainDateInLeapYearGetter),
        ] {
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
        Ok(())
    }

    fn install_plain_date_methods(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
    ) -> Result<(), JsError> {
        for (name, native) in [
            ("toString", Native::TemporalPlainDateToString),
            ("toJSON", Native::TemporalPlainDateToJSON),
            ("toLocaleString", Native::TemporalPlainDateToLocaleString),
            ("toPlainDateTime", Native::TemporalPlainDateToPlainDateTime),
            ("toPlainMonthDay", Native::TemporalPlainDateToPlainMonthDay),
            (
                "toPlainYearMonth",
                Native::TemporalPlainDateToPlainYearMonth,
            ),
            ("toZonedDateTime", Native::TemporalPlainDateToZonedDateTime),
            ("with", Native::TemporalPlainDateWith),
            ("withCalendar", Native::TemporalPlainDateWithCalendar),
            ("equals", Native::TemporalPlainDateEquals),
            ("valueOf", Native::TemporalPlainDateValueOf),
            ("add", Native::TemporalPlainDateAdd),
            ("subtract", Native::TemporalPlainDateSubtract),
            ("until", Native::TemporalPlainDateUntil),
            ("since", Native::TemporalPlainDateSince),
        ] {
            self.set_builtin_named(p, prototype, name, native)?;
        }
        Ok(())
    }

    fn install_plain_date_to_string_tag(&mut self, prototype: Value) -> Result<(), JsError> {
        if let Some(symbol) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
        {
            let tag = self.allocate_string("Temporal.PlainDate".into());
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
        Ok(())
    }
}
