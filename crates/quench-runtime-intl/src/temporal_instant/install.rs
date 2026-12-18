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
            (quench_runtime::static_atom!("from"), Native::TemporalInstantFrom),
            (quench_runtime::static_atom!("compare"), Native::TemporalInstantCompare),
            (
                quench_runtime::static_atom!("fromEpochMilliseconds"),
                Native::TemporalInstantFromEpochMilliseconds,
            ),
            (
                quench_runtime::static_atom!("fromEpochNanoseconds"),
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
                quench_runtime::static_atom!("epochNanoseconds"),
                Native::TemporalInstantEpochNanosecondsGetter,
            ),
            (
                quench_runtime::static_atom!("epochMilliseconds"),
                Native::TemporalInstantEpochMillisecondsGetter,
            ),
        ] {
            self.install_getter(prototype, name, native)?;
        }
        Ok(())
    }

    fn install_instant_methods(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
    ) -> Result<(), JsError> {
        for (name, native) in [
            (quench_runtime::static_atom!("toString"), Native::TemporalInstantToString),
            (quench_runtime::static_atom!("toLocaleString"), Native::TemporalToLocaleString),
            (quench_runtime::static_atom!("toJSON"), Native::TemporalInstantToJSON),
            (quench_runtime::static_atom!("valueOf"), Native::TemporalInstantValueOf),
            (quench_runtime::static_atom!("equals"), Native::TemporalInstantEquals),
            (quench_runtime::static_atom!("add"), Native::TemporalInstantAdd),
            (quench_runtime::static_atom!("subtract"), Native::TemporalInstantSubtract),
            (quench_runtime::static_atom!("round"), Native::TemporalInstantRound),
            (quench_runtime::static_atom!("since"), Native::TemporalInstantSince),
            (quench_runtime::static_atom!("until"), Native::TemporalInstantUntil),
            (
                quench_runtime::static_atom!("toZonedDateTimeISO"),
                Native::TemporalInstantToZonedDateTimeISO,
            ),
        ] {
            self.set_builtin_named(p, prototype, name, native)?;
        }
        Ok(())
    }

}
