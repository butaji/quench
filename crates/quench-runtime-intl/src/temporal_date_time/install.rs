use super::*;

const DATE_TIME_GETTERS: [(quench_runtime::bytecode::Atom, Native); 22] = [
    (quench_runtime::static_atom!("calendarId"), Native::TemporalPlainDateTimeCalendarIdGetter),
    (quench_runtime::static_atom!("year"), Native::TemporalPlainDateTimeYearGetter),
    (quench_runtime::static_atom!("month"), Native::TemporalPlainDateTimeMonthGetter),
    (quench_runtime::static_atom!("monthCode"), Native::TemporalPlainDateTimeMonthCodeGetter),
    (quench_runtime::static_atom!("day"), Native::TemporalPlainDateTimeDayGetter),
    (quench_runtime::static_atom!("era"), Native::TemporalPlainDateTimeEraGetter),
    (quench_runtime::static_atom!("eraYear"), Native::TemporalPlainDateTimeEraYearGetter),
    (quench_runtime::static_atom!("dayOfWeek"), Native::TemporalPlainDateTimeDayOfWeekGetter),
    (quench_runtime::static_atom!("dayOfYear"), Native::TemporalPlainDateTimeDayOfYearGetter),
    (quench_runtime::static_atom!("weekOfYear"), Native::TemporalPlainDateTimeWeekOfYearGetter),
    (quench_runtime::static_atom!("yearOfWeek"), Native::TemporalPlainDateTimeYearOfWeekGetter),
    (quench_runtime::static_atom!("daysInWeek"), Native::TemporalPlainDateTimeDaysInWeekGetter),
    (quench_runtime::static_atom!("daysInMonth"),
        Native::TemporalPlainDateTimeDaysInMonthGetter,
    ),
    (quench_runtime::static_atom!("daysInYear"), Native::TemporalPlainDateTimeDaysInYearGetter),
    (quench_runtime::static_atom!("monthsInYear"),
        Native::TemporalPlainDateTimeMonthsInYearGetter,
    ),
    (quench_runtime::static_atom!("inLeapYear"), Native::TemporalPlainDateTimeInLeapYearGetter),
    (quench_runtime::static_atom!("hour"), Native::TemporalPlainDateTimeHourGetter),
    (quench_runtime::static_atom!("minute"), Native::TemporalPlainDateTimeMinuteGetter),
    (quench_runtime::static_atom!("second"), Native::TemporalPlainDateTimeSecondGetter),
    (quench_runtime::static_atom!("millisecond"),
        Native::TemporalPlainDateTimeMillisecondGetter,
    ),
    (quench_runtime::static_atom!("microsecond"),
        Native::TemporalPlainDateTimeMicrosecondGetter,
    ),
    (quench_runtime::static_atom!("nanosecond"), Native::TemporalPlainDateTimeNanosecondGetter),
];

#[quench_macros::ext(TemporalDateTimeInstallVm)]
impl Vm {
    pub(crate) fn install_temporal_plain_date_time(
        &mut self,
        p: &ResidualProgram,
        temporal: Value,
    ) -> Result<(), JsError> {
        let constructor =
            self.native_in(Native::TemporalPlainDateTime, temporal, Some(self.realm.globals));
        self.set_builtin_function_name(constructor, quench_runtime::static_atom!("PlainDateTime"))?;
        let prototype = self.object();
        self.link_frozen_constructor(constructor, prototype)?;
        self.set_builtin_named(p, constructor, quench_runtime::static_atom!("from"), Native::TemporalPlainDateTimeFrom)?;
        self.set_builtin_named(
            p,
            constructor,
            quench_runtime::static_atom!("compare"),
            Native::TemporalPlainDateTimeCompare,
        )?;
        self.install_plain_date_time_methods(p, prototype)?;
        self.install_plain_date_time_getters(prototype)?;
        self.set_builtin_named(p, prototype, quench_runtime::static_atom!("equals"), Native::TemporalPlainDateTimeEquals)?;
        self.install_temporal_to_string_tag(prototype, "PlainDateTime")?;
        self.set_builtin_value_named(temporal, quench_runtime::static_atom!("PlainDateTime"), constructor)
    }

    fn install_plain_date_time_methods(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
    ) -> Result<(), JsError> {
        for (name, native) in [
            (quench_runtime::static_atom!("add"), Native::TemporalPlainDateTimeAdd),
            (quench_runtime::static_atom!("subtract"), Native::TemporalPlainDateTimeSubtract),
            (quench_runtime::static_atom!("round"), Native::TemporalPlainDateTimeRound),
            (quench_runtime::static_atom!("until"), Native::TemporalPlainDateTimeUntil),
            (quench_runtime::static_atom!("since"), Native::TemporalPlainDateTimeSince),
            (quench_runtime::static_atom!("toString"), Native::TemporalPlainDateTimeToString),
            (quench_runtime::static_atom!("toLocaleString"), Native::TemporalToLocaleString),
            (quench_runtime::static_atom!("toJSON"), Native::TemporalPlainDateTimeToJSON),
            (quench_runtime::static_atom!("toPlainDate"), Native::TemporalPlainDateTimeToPlainDate),
            (quench_runtime::static_atom!("toPlainTime"), Native::TemporalPlainDateTimeToPlainTime),
            (
                quench_runtime::static_atom!("toZonedDateTime"),
                Native::TemporalPlainDateTimeToZonedDateTime,
            ),
            (quench_runtime::static_atom!("with"), Native::TemporalPlainDateTimeWith),
            (quench_runtime::static_atom!("withCalendar"), Native::TemporalPlainDateTimeWithCalendar),
            (quench_runtime::static_atom!("withPlainTime"), Native::TemporalPlainDateTimeWithPlainTime),
            (quench_runtime::static_atom!("valueOf"), Native::TemporalPlainDateTimeValueOf),
        ] {
            self.set_builtin_named(p, prototype, name, native)?;
        }
        Ok(())
    }

    fn install_plain_date_time_getters(&mut self, prototype: Value) -> Result<(), JsError> {
        for (name, native) in DATE_TIME_GETTERS {
            self.install_getter(prototype, name, native)?;
        }
        Ok(())
    }

}
