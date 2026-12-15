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
            self.install_getter(prototype, name, native)?;
        }
        Ok(())
    }

}
