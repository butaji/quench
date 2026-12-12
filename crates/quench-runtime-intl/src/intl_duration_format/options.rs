use super::*;

#[quench_macros::ext(IntlDurationFormatOptionsVm)]
impl Vm {
    pub(super) fn resolve_duration_format_options(
        &mut self,
        p: &ResidualProgram,
        raw: FxHashMap<&'static str, String>,
        requested_locale: &str,
    ) -> Result<DurationFormatOptions, JsError> {
        if let Some(matcher) = raw.get("localeMatcher")
            && !matches!(matcher.as_str(), "lookup" | "best fit")
        {
            return Err(self.range_error(p, "invalid localeMatcher".into()));
        }
        let style = raw.get("style").cloned().unwrap_or_else(|| "short".into());
        if !matches!(style.as_str(), "long" | "short" | "narrow" | "digital") {
            return Err(self.range_error(p, "invalid style".into()));
        }
        let requested_numbering = raw.get("numberingSystem").cloned();
        if let Some(numbering) = requested_numbering.as_deref()
            && !quench_intl::valid_unicode_type(numbering)
        {
            return Err(self.range_error(p, "invalid numberingSystem".into()));
        }
        let (numbering_system, locale) =
            resolve_duration_numbering(requested_locale, requested_numbering);
        let (units, displays) = self.resolve_duration_units(p, &raw, &style)?;
        let fractional_digits = raw
            .get("fractionalDigits")
            .and_then(|value| value.parse::<usize>().ok());
        Ok(DurationFormatOptions {
            locale,
            numbering_system,
            style,
            units,
            displays,
            fractional_digits,
        })
    }

    fn resolve_duration_units(
        &mut self,
        p: &ResidualProgram,
        raw: &FxHashMap<&'static str, String>,
        style: &str,
    ) -> Result<(Vec<String>, Vec<String>), JsError> {
        let mut units = Vec::with_capacity(DURATION_FIELDS.len());
        let mut displays = Vec::with_capacity(DURATION_FIELDS.len());
        let mut previous_numeric = false;
        for (index, unit) in DURATION_FIELDS.iter().enumerate() {
            let explicit = raw.get(unit).cloned();
            let value = explicit.clone().unwrap_or_else(|| {
                default_duration_unit_style(unit, index, previous_numeric, style)
            });
            if !valid_duration_unit_style(index, &value)
                || (previous_numeric
                    && explicit.is_some()
                    && !matches!(value.as_str(), "numeric" | "2-digit"))
            {
                return Err(self.range_error(p, "invalid unit style".into()));
            }
            previous_numeric = matches!(value.as_str(), "numeric" | "2-digit");
            let display_key = display_option_name(unit);
            let display = raw.get(display_key).cloned().unwrap_or_else(|| {
                default_duration_display(explicit.is_some(), &value, style, unit)
            });
            if !matches!(display.as_str(), "auto" | "always") {
                return Err(self.range_error(p, "invalid display".into()));
            }
            units.push(value);
            displays.push(display);
        }
        Ok((units, displays))
    }
}

fn resolve_duration_numbering(
    requested_locale: &str,
    requested_numbering: Option<String>,
) -> (String, String) {
    let locale_numbering = locale_numbering_system(requested_locale);
    let selected_option =
        requested_numbering.filter(|numbering| quench_intl::valid_numbering_system(numbering));
    let numbering_system = selected_option
        .clone()
        .unwrap_or_else(|| locale_numbering.clone());
    let locale = resolve_duration_locale(requested_locale, selected_option.as_deref());
    (numbering_system, locale)
}

fn resolve_duration_locale(requested_locale: &str, selected_option: Option<&str>) -> String {
    let locale_extension = locale_numbering_extension(requested_locale);
    match selected_option {
        Some(value) if locale_extension.as_deref() == Some(value) => requested_locale.to_owned(),
        Some(_) => strip_numbering_extension(requested_locale),
        None if locale_extension
            .as_deref()
            .is_some_and(quench_intl::valid_numbering_system) =>
        {
            requested_locale.to_owned()
        }
        None if locale_extension.is_some() => strip_numbering_extension(requested_locale),
        None => requested_locale.to_owned(),
    }
}

const DISPLAY_OPTION_NAMES: &[(&str, &str)] = &[
    ("years", "yearsDisplay"),
    ("months", "monthsDisplay"),
    ("weeks", "weeksDisplay"),
    ("days", "daysDisplay"),
    ("hours", "hoursDisplay"),
    ("minutes", "minutesDisplay"),
    ("seconds", "secondsDisplay"),
    ("milliseconds", "millisecondsDisplay"),
    ("microseconds", "microsecondsDisplay"),
    ("nanoseconds", "nanosecondsDisplay"),
];

fn display_option_name(unit: &str) -> &'static str {
    DISPLAY_OPTION_NAMES
        .iter()
        .find(|(name, _)| *name == unit)
        .map_or_else(
            || unreachable!("duration unit table is closed"),
            |(_, display)| *display,
        )
}

fn default_duration_unit_style(
    unit: &str,
    index: usize,
    previous_numeric: bool,
    style: &str,
) -> String {
    if style == "digital" {
        return match unit {
            "hours" => "numeric",
            "minutes" | "seconds" => "2-digit",
            _ if index > DAYS_INDEX => "numeric",
            _ => "short",
        }
        .into();
    }
    if !previous_numeric {
        return "short".into();
    }
    match unit {
        "minutes" | "seconds" => "2-digit".into(),
        _ => "numeric".into(),
    }
}

fn valid_duration_unit_style(index: usize, style: &str) -> bool {
    if index < HOURS_INDEX {
        matches!(style, "long" | "short" | "narrow")
    } else {
        matches!(style, "long" | "short" | "narrow" | "numeric" | "2-digit")
    }
}

fn default_duration_display(explicit: bool, unit_style: &str, style: &str, unit: &str) -> String {
    if (explicit && !matches!(unit_style, "numeric" | "2-digit"))
        || (style == "digital" || matches!(unit_style, "numeric" | "2-digit"))
            && matches!(unit, "hours" | "minutes" | "seconds")
    {
        "always"
    } else {
        "auto"
    }
    .into()
}

fn locale_numbering_system(locale: &str) -> String {
    locale
        .split_once("-u-nu-")
        .and_then(|(_, ext)| ext.split('-').next())
        .filter(|system| quench_intl::valid_numbering_system(system))
        .map(str::to_owned)
        .unwrap_or_else(|| quench_intl::default_numbering_system(locale).into())
}

fn locale_numbering_extension(locale: &str) -> Option<String> {
    locale
        .split_once("-u-nu-")
        .and_then(|(_, extension)| extension.split('-').next())
        .map(str::to_owned)
}

fn strip_numbering_extension(locale: &str) -> String {
    locale
        .split_once("-u-nu-")
        .map_or_else(|| locale.into(), |(base, _)| base.into())
}
