use super::*;

#[quench_macros::ext(IntlDatetimeResolvedVm)]
impl Vm {
    fn date_time_resolved_options(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let locale = self
            .date_time_locale(this)
            .ok_or_else(|| self.type_error(p, "incompatible DateTimeFormat receiver".into()))?;
        let result = self.allocate_object(Self::empty_object(self.prototypes.object_proto));
        let resolved = self
            .date_time_slot(this, DATE_TIME_FORMAT_RESOLVED_SLOT)
            .unwrap_or(Value::UNDEFINED);
        self.resolved_identity_fields(result, locale, resolved)?;
        self.resolved_hour_fields(result, resolved)?;
        self.resolved_component_fields(result, resolved)?;
        Ok(result)
    }

    /// The locale, calendar, numbering system and time zone of a resolved formatter.
    fn resolved_identity_fields(
        &mut self,
        result: Value,
        locale: String,
        resolved: Value,
    ) -> Result<(), JsError> {
        let locale = self.allocate_string(locale.into());
        let calendar = self
            .date_time_option(resolved, "calendar")
            .unwrap_or_else(|| self.allocate_string("gregory".into()));
        let numbering_system = self
            .date_time_option(resolved, "numberingSystem")
            .unwrap_or_else(|| self.allocate_string("latn".into()));
        let time_zone = self
            .date_time_option(resolved, "timeZone")
            .unwrap_or_else(|| self.allocate_string(DEFAULT_TIME_ZONE.into()));
        self.set_date_time_property(result, "locale", locale)?;
        self.set_date_time_property(result, "calendar", calendar)?;
        self.set_date_time_property(result, "numberingSystem", numbering_system)?;
        self.set_date_time_property(result, "timeZone", time_zone)
    }

    /// The hour cycle and hour12 of a formatter that shows an hour.
    fn resolved_hour_fields(&mut self, result: Value, resolved: Value) -> Result<(), JsError> {
        let has_hour = self.has_option(resolved, "hour") || self.has_option(resolved, "timeStyle");
        if !has_hour {
            return Ok(());
        }
        if let Some(value) = self.date_time_option(resolved, "hourCycle") {
            self.set_date_time_property(result, "hourCycle", value)?;
        }
        if let Some(value) = self.date_time_option(resolved, "hour12") {
            self.set_date_time_property(result, "hour12", value)?;
        }
        Ok(())
    }

    /// The style and component options a formatter set, copied as they were resolved.
    fn resolved_component_fields(&mut self, result: Value, resolved: Value) -> Result<(), JsError> {
        for name in [
            "dateStyle",
            "timeStyle",
            "weekday",
            "era",
            "year",
            "month",
            "day",
            "dayPeriod",
            "hour",
            "minute",
            "second",
            "fractionalSecondDigits",
            "timeZoneName",
        ] {
            if let Some(value) = self.date_time_option(resolved, name) {
                self.set_date_time_property(result, name, value)?;
            }
        }
        Ok(())
    }
}
