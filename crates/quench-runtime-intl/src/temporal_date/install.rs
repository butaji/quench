use super::*;

#[quench_macros::ext(TemporalDateInstallVm)]
impl Vm {
    pub(crate) fn install_temporal_plain_date(
        &mut self,
        p: &ResidualProgram,
        temporal: Value,
    ) -> Result<(), JsError> {
        let constructor =
            self.native_in(Native::TemporalPlainDate, temporal, Some(self.realm.globals));
        self.set_builtin_function_name(constructor, quench_runtime::static_atom!("PlainDate"))?;
        let prototype = self.object();
        self.proto.temporal_plain_date = prototype;
        self.link_frozen_constructor(constructor, prototype)?;
        for (name, native) in [
            (quench_runtime::static_atom!("from"), Native::TemporalPlainDateFrom),
            (quench_runtime::static_atom!("compare"), Native::TemporalPlainDateCompare),
        ] {
            self.set_builtin_named(p, constructor, name, native)?;
        }
        self.install_plain_date_getters(prototype)?;
        self.install_plain_date_methods(p, prototype)?;
        self.install_temporal_to_string_tag(prototype, "PlainDate")?;
        self.set_builtin_value_named(temporal, quench_runtime::static_atom!("PlainDate"), constructor)
    }

    fn install_plain_date_getters(&mut self, prototype: Value) -> Result<(), JsError> {
        for (name, native) in [
            (quench_runtime::static_atom!("calendarId"), Native::TemporalPlainDateCalendarIdGetter),
            (quench_runtime::static_atom!("year"), Native::TemporalPlainDateYearGetter),
            (quench_runtime::static_atom!("month"), Native::TemporalPlainDateMonthGetter),
            (quench_runtime::static_atom!("monthCode"), Native::TemporalPlainDateMonthCodeGetter),
            (quench_runtime::static_atom!("day"), Native::TemporalPlainDateDayGetter),
            (quench_runtime::static_atom!("era"), Native::TemporalPlainDateEraGetter),
            (quench_runtime::static_atom!("eraYear"), Native::TemporalPlainDateEraYearGetter),
            (quench_runtime::static_atom!("dayOfWeek"), Native::TemporalPlainDateDayOfWeekGetter),
            (quench_runtime::static_atom!("dayOfYear"), Native::TemporalPlainDateDayOfYearGetter),
            (quench_runtime::static_atom!("weekOfYear"), Native::TemporalPlainDateWeekOfYearGetter),
            (quench_runtime::static_atom!("yearOfWeek"), Native::TemporalPlainDateYearOfWeekGetter),
            (quench_runtime::static_atom!("daysInWeek"), Native::TemporalPlainDateDaysInWeekGetter),
            (quench_runtime::static_atom!("daysInMonth"), Native::TemporalPlainDateDaysInMonthGetter),
            (quench_runtime::static_atom!("daysInYear"), Native::TemporalPlainDateDaysInYearGetter),
            (quench_runtime::static_atom!("monthsInYear"), Native::TemporalPlainDateMonthsInYearGetter),
            (quench_runtime::static_atom!("inLeapYear"), Native::TemporalPlainDateInLeapYearGetter),
        ] {
            self.install_getter(prototype, name, native)?;
        }
        Ok(())
    }

    fn install_plain_date_methods(
        &mut self,
        p: &ResidualProgram,
        prototype: Value,
    ) -> Result<(), JsError> {
        for (name, native) in [
            (quench_runtime::static_atom!("toString"), Native::TemporalPlainDateToString),
            (quench_runtime::static_atom!("toJSON"), Native::TemporalPlainDateToJSON),
            (quench_runtime::static_atom!("toLocaleString"), Native::TemporalPlainDateToLocaleString),
            (quench_runtime::static_atom!("toPlainDateTime"), Native::TemporalPlainDateToPlainDateTime),
            (quench_runtime::static_atom!("toPlainMonthDay"), Native::TemporalPlainDateToPlainMonthDay),
            (
                quench_runtime::static_atom!("toPlainYearMonth"),
                Native::TemporalPlainDateToPlainYearMonth,
            ),
            (quench_runtime::static_atom!("toZonedDateTime"), Native::TemporalPlainDateToZonedDateTime),
            (quench_runtime::static_atom!("with"), Native::TemporalPlainDateWith),
            (quench_runtime::static_atom!("withCalendar"), Native::TemporalPlainDateWithCalendar),
            (quench_runtime::static_atom!("equals"), Native::TemporalPlainDateEquals),
            (quench_runtime::static_atom!("valueOf"), Native::TemporalPlainDateValueOf),
            (quench_runtime::static_atom!("add"), Native::TemporalPlainDateAdd),
            (quench_runtime::static_atom!("subtract"), Native::TemporalPlainDateSubtract),
            (quench_runtime::static_atom!("until"), Native::TemporalPlainDateUntil),
            (quench_runtime::static_atom!("since"), Native::TemporalPlainDateSince),
        ] {
            self.set_builtin_named(p, prototype, name, native)?;
        }
        Ok(())
    }

}
