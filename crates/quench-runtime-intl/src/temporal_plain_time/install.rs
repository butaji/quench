use super::*;

#[quench_macros::ext(TemporalPlainTimeInstallVm)]
impl Vm {
    pub(super) fn install_plain_time_methods(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
    ) -> Result<(), JsError> {
        for (name, native) in [
            (quench_runtime::static_atom!("add"), Native::TemporalPlainTimeAdd),
            (quench_runtime::static_atom!("subtract"), Native::TemporalPlainTimeSubtract),
            (quench_runtime::static_atom!("equals"), Native::TemporalPlainTimeEquals),
            (quench_runtime::static_atom!("round"), Native::TemporalPlainTimeRound),
            (quench_runtime::static_atom!("until"), Native::TemporalPlainTimeUntil),
            (quench_runtime::static_atom!("since"), Native::TemporalPlainTimeSince),
            (quench_runtime::static_atom!("toString"), Native::TemporalPlainTimeToString),
            (quench_runtime::static_atom!("toLocaleString"), Native::TemporalToLocaleString),
            (quench_runtime::static_atom!("toJSON"), Native::TemporalPlainTimeToJSON),
            (quench_runtime::static_atom!("with"), Native::TemporalPlainTimeWith),
        ] {
            self.set_builtin_named(p, prototype, name, native)?;
        }
        Ok(())
    }

    pub(super) fn install_plain_time_getters(&mut self, prototype: Value) -> Result<(), JsError> {
        for (name, native) in [
            (quench_runtime::static_atom!("hour"), Native::TemporalPlainTimeHourGetter),
            (quench_runtime::static_atom!("minute"), Native::TemporalPlainTimeMinuteGetter),
            (quench_runtime::static_atom!("second"), Native::TemporalPlainTimeSecondGetter),
            (quench_runtime::static_atom!("millisecond"), Native::TemporalPlainTimeMillisecondGetter),
            (quench_runtime::static_atom!("microsecond"), Native::TemporalPlainTimeMicrosecondGetter),
            (quench_runtime::static_atom!("nanosecond"), Native::TemporalPlainTimeNanosecondGetter),
        ] {
            self.install_getter(prototype, name, native)?;
        }
        Ok(())
    }

}
