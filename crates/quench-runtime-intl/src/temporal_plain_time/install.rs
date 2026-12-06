use super::*;

#[quench_macros::ext(TemporalPlainTimeInstallVm)]
impl Vm {
    pub(super) fn install_plain_time_methods(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
    ) -> Result<(), JsError> {
        for (name, native) in [
            ("add", Native::TemporalPlainTimeAdd),
            ("subtract", Native::TemporalPlainTimeSubtract),
            ("equals", Native::TemporalPlainTimeEquals),
            ("round", Native::TemporalPlainTimeRound),
            ("until", Native::TemporalPlainTimeUntil),
            ("since", Native::TemporalPlainTimeSince),
            ("toString", Native::TemporalPlainTimeToString),
            ("toLocaleString", Native::TemporalToLocaleString),
            ("toJSON", Native::TemporalPlainTimeToJSON),
            ("with", Native::TemporalPlainTimeWith),
        ] {
            self.set_builtin_named(p, prototype, name, native)?;
        }
        Ok(())
    }

    pub(super) fn install_plain_time_getters(&mut self, prototype: Value) -> Result<(), JsError> {
        for (name, native) in [
            ("hour", Native::TemporalPlainTimeHourGetter),
            ("minute", Native::TemporalPlainTimeMinuteGetter),
            ("second", Native::TemporalPlainTimeSecondGetter),
            ("millisecond", Native::TemporalPlainTimeMillisecondGetter),
            ("microsecond", Native::TemporalPlainTimeMicrosecondGetter),
            ("nanosecond", Native::TemporalPlainTimeNanosecondGetter),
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

    pub(super) fn install_plain_time_to_string_tag(
        &mut self,
        prototype: Value,
    ) -> Result<(), JsError> {
        if let Some(symbol) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
        {
            let value = self.allocate_string("Temporal.PlainTime".into());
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
