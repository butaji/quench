use super::*;
use crate::intl_namespace::OptionValue;

#[quench_macros::ext(IntlDatetimeResolvedVm)]
impl Vm {
    pub(super) fn date_time_resolved_options(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let locale = self
            .date_time_locale(this)
            .ok_or_else(|| self.type_error(p, "incompatible DateTimeFormat receiver".into()))?;
        let resolved = self
            .date_time_slot(this, HiddenSlot::DateTimeFormatResolved)
            .unwrap_or(Value::UNDEFINED);
        let rows = self.date_time_resolved_rows(locale, resolved);
        self.plain_object_from_rows(&rows)
    }

    /// The locale, calendar, numbering system and time zone of a resolved formatter, then the hour
    /// cycle and hour12 of one that shows an hour, then the style and component options it set.
    fn date_time_resolved_rows(
        &self,
        locale: String,
        resolved: Value,
    ) -> Vec<(&'static str, OptionValue)> {
        let option = |name: &str| {
            self.date_time_option(resolved, name)
                .map_or(OptionValue::Absent, OptionValue::Val)
        };
        let or_default = |name: &str, fallback: &str| {
            self.date_time_option(resolved, name)
                .map_or_else(|| OptionValue::Str(fallback.into()), OptionValue::Val)
        };
        let mut rows = vec![
            ("locale", OptionValue::Str(locale)),
            ("calendar", or_default("calendar", CalendarId::Gregory.name())),
            ("numberingSystem", or_default("numberingSystem", "latn")),
            ("timeZone", or_default("timeZone", DEFAULT_TIME_ZONE)),
        ];
        if self.has_option(resolved, "hour") || self.has_option(resolved, "timeStyle") {
            rows.push(("hourCycle", option("hourCycle")));
            rows.push(("hour12", option("hour12")));
        }
        for &name in ["dateStyle", "timeStyle"]
            .iter()
            .chain(super::options::DATE_TIME_COMPONENT_OPTIONS)
        {
            rows.push((name, option(name)));
        }
        rows
    }
}
