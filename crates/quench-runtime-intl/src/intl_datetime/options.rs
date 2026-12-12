use super::*;

mod locale;
mod normalize;

use locale::{hour_cycle_for, locale_unicode_value, remove_locale_unicode_key};
pub(crate) use normalize::IntlDatetimeNormalizeVm;

/// The largest fractional second digit count `fractionalSecondDigits` accepts.
const DATE_TIME_MAX_FRACTIONAL_DIGITS: f64 = 3.0;
/// The length of a Unicode extension key, such as `ca` or `nu`.
const DATE_TIME_UNICODE_KEY_LENGTH: usize = 2;
/// The date and time component options, in `resolvedOptions` order: those a `dateStyle` or
/// `timeStyle` may not be combined with.
pub(super) const DATE_TIME_COMPONENT_OPTIONS: &[&str] = &[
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
];

/// Which date and time components an options read has set so far.
#[derive(Default)]
pub(crate) struct OptionFlags {
    has_date: bool,
    has_time: bool,
    any: bool,
}

impl OptionFlags {
    /// Whether no date component is set and the style names no date.
    fn date_unset(&self, date_style: bool) -> bool {
        !self.has_date && !date_style
    }

    /// Whether no time component is set and the style names no time.
    fn time_unset(&self, time_style: bool) -> bool {
        !self.has_time && !time_style
    }

    /// Whether neither a date nor a time component is set.
    fn components_unset(&self) -> bool {
        !self.has_date && !self.has_time
    }
}

#[quench_macros::ext(IntlDatetimeOptionsVm)]
impl Vm {
    fn date_time_options(
        &mut self,
        p: &ResidualProgram,
        options: Option<Value>,
        defaults: DateTimeDefaults,
        locale: &str,
    ) -> Result<(bool, bool, Value), JsError> {
        let options = match options.filter(|value| !value.is_undefined()) {
            Some(value) if value.is_null() => {
                return Err(self.type_error(p, "options must not be null".into()));
            }
            Some(value) => self.box_object(value)?,
            None => self.allocate_object(Self::empty_object(Value::NULL)),
        };
        let locale = quench_intl::sanitize_datetime_locale(locale);
        let resolved = self.allocate_object(Self::empty_object(self.proto.object));
        self.with_call_roots([options, resolved], |vm| {
            vm.date_time_options_from(p, options, defaults, &locale, resolved)
        })
    }

    fn date_time_options_from(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        defaults: DateTimeDefaults,
        locale: &str,
        resolved: Value,
    ) -> Result<(bool, bool, Value), JsError> {
        let locale = locale.to_owned();
        let (locale_calendar, locale_numbering_system) =
            self.set_resolved_calendar_fields(resolved, &locale)?;
        let temporal_zoned = matches!(defaults, DateTimeDefaults::TemporalZonedDateTime(_));
        if temporal_zoned {
            self.reject_zoned_time_zone(p, options)?;
        }
        let mut flags = OptionFlags::default();
        self.read_date_time_options(p, options, temporal_zoned, resolved, &mut flags)?;
        self.default_fractional_time(resolved, defaults, &mut flags)?;
        let temporal_defaults = needs_temporal_defaults(defaults, &flags);
        self.apply_default_components(resolved, defaults, temporal_zoned, &mut flags)?;
        if temporal_defaults {
            self.set_date_time_property(
                resolved,
                DATE_TIME_FORMAT_TEMPORAL_DEFAULTS_SLOT,
                Value::TRUE,
            )?;
        }
        self.finalize_resolved_locale(
            resolved,
            locale,
            &locale_calendar,
            &locale_numbering_system,
        )?;
        self.validate_style_options(p, resolved, defaults)?;
        Ok((flags.has_date, flags.has_time, resolved))
    }

    /// Fractional seconds alone still show a time when the defaults call for one.
    fn default_fractional_time(
        &mut self,
        resolved: Value,
        defaults: DateTimeDefaults,
        flags: &mut OptionFlags,
    ) -> Result<(), JsError> {
        let fractional_seconds_only = self.has_option(resolved, "fractionalSecondDigits")
            && !flags.has_date
            && !flags.has_time;
        if fractional_seconds_only && defaults.has_time_components() {
            self.set_default_time_components(resolved)?;
            flags.has_time = true;
        }
        Ok(())
    }

    /// Stores the calendar and numbering system the locale resolves to, returning them.
    fn set_resolved_calendar_fields(
        &mut self,
        resolved: Value,
        locale: &str,
    ) -> Result<(String, String), JsError> {
        let locale_calendar = locale_unicode_value(locale, "ca")
            .map(|calendar| quench_intl::calendar_alias(&calendar))
            .filter(|calendar| quench_intl::valid_calendar(calendar))
            .unwrap_or_else(|| "gregory".into());
        let locale_numbering_system = locale_unicode_value(locale, "nu")
            .filter(|system| quench_intl::valid_numbering_system(system))
            .unwrap_or_else(|| quench_intl::default_numbering_system(locale).into());
        let calendar_value = self.allocate_string(locale_calendar.clone().into());
        self.set_date_time_property(resolved, "calendar", calendar_value)?;
        let numbering_value = self.allocate_string(locale_numbering_system.clone().into());
        self.set_date_time_property(resolved, "numberingSystem", numbering_value)?;
        Ok((locale_calendar, locale_numbering_system))
    }

    /// Reads every recognised option off `options` into `resolved`, noting the components set.
    fn read_date_time_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
        temporal_zoned: bool,
        resolved: Value,
        flags: &mut OptionFlags,
    ) -> Result<(), JsError> {
        for (key, allowed) in DATE_TIME_OPTIONS {
            if temporal_zoned && *key == "timeZone" {
                continue;
            }
            let atom = self.intern_atom(key);
            let value = self.get_property(p, options, atom)?;
            if value.is_undefined() {
                continue;
            }
            flags.any = true;
            let normalized = self.normalize_date_time_option(p, key, allowed, value, flags)?;
            if let Some(normalized) = normalized {
                let atom = self.intern_atom(key);
                self.set_property(resolved, atom, normalized)?;
            }
        }
        Ok(())
    }

    /// Rejects a `timeZone` option on a zoned Temporal value, which carries its own zone.
    fn reject_zoned_time_zone(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<(), JsError> {
        let time_zone_atom = self.intern_atom("timeZone");
        if !self
            .get_property(p, options, time_zone_atom)?
            .is_undefined()
        {
            return Err(self.type_error(p, "timeZone option is not allowed".into()));
        }
        Ok(())
    }

    /// Fills in the date and time components the defaults of `defaults` call for.
    fn apply_default_components(
        &mut self,
        resolved: Value,
        defaults: DateTimeDefaults,
        temporal_zoned: bool,
        flags: &mut OptionFlags,
    ) -> Result<(), JsError> {
        let date_unset = flags.date_unset(self.has_option(resolved, "dateStyle"));
        let time_unset = flags.time_unset(self.has_option(resolved, "timeStyle"));
        match defaults {
            DateTimeDefaults::Format if !flags.any || flags.components_unset() => {
                self.set_date_defaults(resolved, flags)?;
            }
            DateTimeDefaults::Date if date_unset => self.set_date_defaults(resolved, flags)?,
            DateTimeDefaults::Time if time_unset => self.set_time_defaults(resolved, flags)?,
            DateTimeDefaults::DateAndTime if date_unset && time_unset => {
                self.set_date_defaults(resolved, flags)?;
                self.set_time_defaults(resolved, flags)?;
            }
            DateTimeDefaults::Temporal(components)
            | DateTimeDefaults::TemporalZonedDateTime(components)
                if date_unset && time_unset =>
            {
                let zone_name = temporal_zoned && !flags.any;
                self.set_temporal_components(resolved, components, zone_name, flags)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn set_date_defaults(
        &mut self,
        resolved: Value,
        flags: &mut OptionFlags,
    ) -> Result<(), JsError> {
        flags.has_date = true;
        self.set_default_date_components(resolved)
    }

    fn set_time_defaults(
        &mut self,
        resolved: Value,
        flags: &mut OptionFlags,
    ) -> Result<(), JsError> {
        flags.has_time = true;
        self.set_default_time_components(resolved)
    }

    /// Sets the components of a Temporal value's defaults, and a short zone name when it has none.
    fn set_temporal_components(
        &mut self,
        resolved: Value,
        components: &[(&str, &str)],
        add_zone_name: bool,
        flags: &mut OptionFlags,
    ) -> Result<(), JsError> {
        for (component, value) in components {
            let value = self.allocate_string((*value).into());
            self.set_date_time_property(resolved, component, value)?;
            if matches!(*component, "year" | "month" | "day") {
                flags.has_date = true;
            } else {
                flags.has_time = true;
            }
        }
        if add_zone_name {
            let time_zone_name = self.allocate_string("short".into());
            self.set_date_time_property(resolved, "timeZoneName", time_zone_name)?;
        }
        Ok(())
    }

    fn set_default_date_components(&mut self, options: Value) -> Result<(), JsError> {
        let numeric = self.allocate_string("numeric".into());
        for name in ["year", "month", "day"] {
            self.set_date_time_property(options, name, numeric)?;
        }
        Ok(())
    }

    fn set_default_time_components(&mut self, options: Value) -> Result<(), JsError> {
        let numeric = self.allocate_string("numeric".into());
        for name in ["hour", "minute", "second"] {
            self.set_date_time_property(options, name, numeric)?;
        }
        Ok(())
    }

    /// Stores the resolved locale, with the calendar, numbering system and hour cycle keys it
    /// no longer uses removed.
    fn finalize_resolved_locale(
        &mut self,
        resolved: Value,
        locale: String,
        locale_calendar: &str,
        locale_numbering_system: &str,
    ) -> Result<(), JsError> {
        let mut resolved_locale = locale;
        if self
            .date_time_option(resolved, "calendar")
            .and_then(|value| self.string_value(value))
            .is_some_and(|calendar| calendar != locale_calendar)
        {
            resolved_locale = remove_locale_unicode_key(&resolved_locale, "ca");
        }
        if self
            .date_time_option(resolved, "numberingSystem")
            .and_then(|value| self.string_value(value))
            .is_some_and(|system| system != locale_numbering_system)
        {
            resolved_locale = remove_locale_unicode_key(&resolved_locale, "nu");
        }
        if self.has_option(resolved, "hour")
            || self.has_option(resolved, "timeStyle")
            || self.has_option(resolved, "hour12")
            || self.has_option(resolved, "hourCycle")
        {
            self.resolve_date_time_hour_cycle(resolved, &mut resolved_locale)?;
        }
        let locale_atom = self.intern_atom("\0locale");
        let locale_value = self.allocate_string(resolved_locale.into());
        self.set_property(resolved, locale_atom, locale_value)
    }

    /// Rejects a style combined with components it forbids for the defaults in use.
    fn validate_style_options(
        &mut self,
        p: &ResidualProgram,
        resolved: Value,
        defaults: DateTimeDefaults,
    ) -> Result<(), JsError> {
        if !(self.has_option(resolved, "dateStyle") || self.has_option(resolved, "timeStyle")) {
            return Ok(());
        }
        let forbidden_style = match defaults {
            DateTimeDefaults::Date => Some("timeStyle"),
            DateTimeDefaults::Time => Some("dateStyle"),
            DateTimeDefaults::Temporal(_) if !defaults.has_time_components() => Some("timeStyle"),
            DateTimeDefaults::Temporal(components)
                if !components
                    .iter()
                    .any(|(name, _)| matches!(*name, "year" | "month" | "day")) =>
            {
                Some("dateStyle")
            }
            _ => None,
        };
        if forbidden_style.is_some_and(|style| self.has_option(resolved, style)) {
            return Err(self.type_error(
                p,
                "style is incompatible with required date/time components".into(),
            ));
        }
        if DATE_TIME_COMPONENT_OPTIONS
            .iter()
            .any(|key| self.has_option(resolved, key))
        {
            return Err(self.type_error(p, "dateStyle/timeStyle with explicit components".into()));
        }
        Ok(())
    }

    fn resolve_date_time_hour_cycle(
        &mut self,
        options: Value,
        locale: &mut String,
    ) -> Result<(), JsError> {
        let option_cycle = self
            .date_time_option(options, "hourCycle")
            .and_then(|value| self.string_value(value));
        let hour12 = self
            .date_time_option(options, "hour12")
            .and_then(Value::as_bool);
        let extension_cycle = locale_unicode_value(locale, "hc");
        let cycle = hour_cycle_for(
            locale,
            hour12,
            option_cycle.as_deref(),
            extension_cycle.as_deref(),
        );
        if hour12.is_some()
            || extension_cycle
                .as_deref()
                .is_some_and(|value| value != cycle)
        {
            *locale = remove_locale_unicode_key(locale, "hc");
        }
        let cycle_value = self.allocate_string(cycle.into());
        self.set_date_time_property(options, "hourCycle", cycle_value)?;
        let is_hour12 = matches!(cycle, "h11" | "h12");
        let hour12_value = if hour12.unwrap_or(is_hour12) {
            Value::TRUE
        } else {
            Value::FALSE
        };
        self.set_date_time_property(options, "hour12", hour12_value)
    }
}

/// Whether the defaults of `defaults` add the Temporal defaults marker for the formatter.
fn needs_temporal_defaults(defaults: DateTimeDefaults, flags: &OptionFlags) -> bool {
    matches!(
        defaults,
        DateTimeDefaults::Format
            | DateTimeDefaults::Temporal(_)
            | DateTimeDefaults::TemporalZonedDateTime(_)
    ) && (!flags.any || (!flags.has_date && !flags.has_time))
}
