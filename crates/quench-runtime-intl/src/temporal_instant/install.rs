use super::*;

#[quench_macros::ext(TemporalInstantInstallVm)]
impl Vm {
    fn lock_instant_constructor_prototype(&mut self, constructor: Value) -> Result<(), JsError> {
        let key = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(key),
            PropertyAttributes::FROZEN,
        );
        Ok(())
    }

    fn install_instant_statics(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
    ) -> Result<(), JsError> {
        for (name, native) in [
            ("from", Native::TemporalInstantFrom),
            ("compare", Native::TemporalInstantCompare),
            (
                "fromEpochMilliseconds",
                Native::TemporalInstantFromEpochMilliseconds,
            ),
            (
                "fromEpochNanoseconds",
                Native::TemporalInstantFromEpochNanoseconds,
            ),
        ] {
            self.set_builtin_named(p, constructor, name, native)?;
        }
        Ok(())
    }

    fn install_instant_accessors(&mut self, prototype: Value) -> Result<(), JsError> {
        for (name, native) in [
            (
                "epochNanoseconds",
                Native::TemporalInstantEpochNanosecondsGetter,
            ),
            (
                "epochMilliseconds",
                Native::TemporalInstantEpochMillisecondsGetter,
            ),
        ] {
            let getter = self.native_value(native);
            self.set_builtin_function_name(getter, &format!("get {name}"))?;
            let key = self.intern_atom(name);
            self.set_property_with_attributes(
                prototype,
                key,
                Value::UNDEFINED,
                PropertyAttributes::builtin_accessor(Some(getter), None),
            )?;
        }
        Ok(())
    }

    fn install_instant_methods(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
    ) -> Result<(), JsError> {
        for (name, native) in [
            ("toString", Native::TemporalInstantToString),
            ("toLocaleString", Native::TemporalToLocaleString),
            ("toJSON", Native::TemporalInstantToJSON),
            ("valueOf", Native::TemporalInstantValueOf),
            ("equals", Native::TemporalInstantEquals),
            ("add", Native::TemporalInstantAdd),
            ("subtract", Native::TemporalInstantSubtract),
            ("round", Native::TemporalInstantRound),
            ("since", Native::TemporalInstantSince),
            ("until", Native::TemporalInstantUntil),
            (
                "toZonedDateTimeISO",
                Native::TemporalInstantToZonedDateTimeISO,
            ),
        ] {
            self.set_builtin_named(p, prototype, name, native)?;
        }
        Ok(())
    }

}
