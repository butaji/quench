use super::*;

use crate::option_read::{get_option, read_option, read_string_option};
use quench_intl::LocaleMatcher;
use crate::temporal_instant_difference::TEMPORAL_DURATION_FIELDS;

#[quench_macros::ext(IntlDurationFormatOptionsVm)]
impl Vm {
    /// Reads every duration option in `resolvedOptions` order, then resolves the defaults.
    pub(super) fn duration_format_options(
        &mut self,
        p: &ResidualProgram,
        value: Option<Value>,
        requested_locale: &str,
    ) -> Result<DurationFormatOptions, JsError> {
        let options = self.get_options_object(p, value)?;
        get_option::<LocaleMatcher>(self, p, options, "localeMatcher")?;
        let requested_numbering = read_string_option(self, p, options, "numberingSystem")?;
        let style = get_option(self, p, options, "style")?.unwrap_or(DurationStyle::Short);
        let mut explicit_units = [None; TEMPORAL_DURATION_FIELDS];
        let mut explicit_displays = [None; TEMPORAL_DURATION_FIELDS];
        for (index, unit) in DURATION_FIELDS.iter().enumerate() {
            explicit_units[index] = get_option(self, p, options, unit)?;
            explicit_displays[index] = get_option(self, p, options, display_option_name(unit))?;
        }
        let fractional_digits = self.read_fractional_digits(p, options)?;
        self.resolve_duration_format_options(
            p,
            DurationRequest {
                numbering: requested_numbering,
                style,
                explicit_units,
                explicit_displays,
                fractional_digits,
            },
            requested_locale,
        )
    }

    /// Reads `fractionalDigits`, an integer from zero through the maximum; `None` where it is absent.
    fn read_fractional_digits(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<Option<usize>, JsError> {
        let value = read_option(self, p, options, "fractionalDigits")?;
        if value.is_undefined() {
            return Ok(None);
        }
        let number = self.to_number(p, value)?;
        if !number.is_finite()
            || number.fract() != 0.0
            || !(0.0..=FRACTIONAL_DIGITS_MAX).contains(&number)
        {
            return Err(self.range_error(p, "invalid fractionalDigits".into()));
        }
        Ok(Some(number as usize))
    }

    fn resolve_duration_format_options(
        &mut self,
        p: &ResidualProgram,
        request: DurationRequest,
        requested_locale: &str,
    ) -> Result<DurationFormatOptions, JsError> {
        let DurationRequest {
            numbering: requested_numbering,
            style,
            explicit_units,
            explicit_displays,
            fractional_digits,
        } = request;
        if let Some(numbering) = requested_numbering.as_deref()
            && !quench_intl::valid_unicode_type(numbering)
        {
            return Err(self.range_error(p, "invalid numberingSystem".into()));
        }
        let (numbering_system, locale) =
            resolve_duration_numbering(requested_locale, requested_numbering);
        let (units, displays) =
            self.resolve_duration_units(p, style, &explicit_units, &explicit_displays)?;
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
        style: DurationStyle,
        explicit_units: &[Option<DurationUnitStyle>],
        explicit_displays: &[Option<DurationDisplay>],
    ) -> Result<(Vec<DurationUnitStyle>, Vec<DurationDisplay>), JsError> {
        let mut units = Vec::with_capacity(TEMPORAL_DURATION_FIELDS);
        let mut displays = Vec::with_capacity(TEMPORAL_DURATION_FIELDS);
        let mut previous_numeric = false;
        for (index, unit) in DURATION_FIELDS.iter().enumerate() {
            let explicit = explicit_units[index];
            let value = explicit.unwrap_or_else(|| {
                default_duration_unit_style(unit, index, previous_numeric, style)
            });
            if !valid_duration_unit_style(index, value)
                || (previous_numeric && explicit.is_some() && !value.is_numeric())
            {
                return Err(self.range_error(p, "invalid unit style".into()));
            }
            previous_numeric = value.is_numeric();
            let display = explicit_displays[index].unwrap_or_else(|| {
                default_duration_display(explicit.is_some(), value, style, unit)
            });
            units.push(value);
            displays.push(display);
        }
        Ok((units, displays))
    }
}

/// The duration options as read, before the defaults of the unset ones are resolved.
pub(super) struct DurationRequest {
    numbering: Option<String>,
    style: DurationStyle,
    explicit_units: [Option<DurationUnitStyle>; 10],
    explicit_displays: [Option<DurationDisplay>; 10],
    fractional_digits: Option<usize>,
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
    style: DurationStyle,
) -> DurationUnitStyle {
    if style == DurationStyle::Digital {
        return match unit {
            "hours" => DurationUnitStyle::Numeric,
            "minutes" | "seconds" => DurationUnitStyle::TwoDigit,
            _ if index > DAYS_INDEX => DurationUnitStyle::Numeric,
            _ => DurationUnitStyle::Short,
        };
    }
    if !previous_numeric {
        return DurationUnitStyle::Short;
    }
    match unit {
        "minutes" | "seconds" => DurationUnitStyle::TwoDigit,
        _ => DurationUnitStyle::Numeric,
    }
}

/// Whether a unit at `index` may take `style`: the date fields take only the text styles.
fn valid_duration_unit_style(index: usize, style: DurationUnitStyle) -> bool {
    index >= HOURS_INDEX || !style.is_numeric()
}

fn default_duration_display(
    explicit: bool,
    unit_style: DurationUnitStyle,
    style: DurationStyle,
    unit: &str,
) -> DurationDisplay {
    if (explicit && !unit_style.is_numeric())
        || (style == DurationStyle::Digital || unit_style.is_numeric())
            && matches!(unit, "hours" | "minutes" | "seconds")
    {
        DurationDisplay::Always
    } else {
        DurationDisplay::Auto
    }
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
