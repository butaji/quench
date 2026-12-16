use super::*;
use crate::intl_datetime_parts::{DateTimeFields, DateTimePartOptions, TemporalKind};

#[quench_macros::ext(IntlDatetimePartOptionsVm)]
impl Vm {
    fn date_time_text(&self, options: Value, name: &str) -> Option<String> {
        self.date_time_option(options, name)
            .and_then(|value| self.string_value(value))
    }

    fn date_time_part_options(
        &self,
        formatter: Value,
        fields: &DateTimeFields,
    ) -> DateTimePartOptions {
        let resolved = self
            .date_time_slot(formatter, HiddenSlot::DateTimeFormatResolved)
            .unwrap_or(Value::UNDEFINED);
        let mut options = self.base_part_options(formatter, resolved, fields);
        if let Some(style) = self.date_time_text(resolved, "dateStyle") {
            intl_datetime_parts::apply_date_style(&mut options, &style);
        }
        if let Some(style) = self.date_time_text(resolved, "timeStyle") {
            intl_datetime_parts::apply_time_style(&mut options, &style);
            self.apply_time_style_zone_name(resolved, &style, fields, &mut options);
        }
        self.apply_temporal_time_defaults(resolved, fields, &mut options);
        self.restrict_plain_date_time_parts(resolved, fields, &mut options);
        restrict_temporal_kind_parts(fields, &mut options);
        default_temporal_components(fields, &mut options);
        options
    }

    /// The part options a formatter's resolved options give before any style or Temporal kind
    /// adjusts them.
    fn base_part_options(
        &self,
        formatter: Value,
        resolved: Value,
        fields: &DateTimeFields,
    ) -> DateTimePartOptions {
        DateTimePartOptions {
            locale: self.date_time_locale(formatter),
            weekday: self.date_time_text(resolved, "weekday"),
            era: self.date_time_text(resolved, "era"),
            year: self.date_time_text(resolved, "year"),
            month: self.date_time_text(resolved, "month"),
            day: self.date_time_text(resolved, "day"),
            hour: self.date_time_text(resolved, "hour"),
            minute: self.date_time_text(resolved, "minute"),
            second: self.date_time_text(resolved, "second"),
            day_period: self.date_time_text(resolved, "dayPeriod"),
            hour_cycle: self.date_time_text(resolved, "hourCycle").or_else(|| {
                self.date_time_locale(formatter).map(|locale| {
                    if locale.starts_with("en") || locale.starts_with("ja") {
                        "h12".into()
                    } else {
                        "h23".into()
                    }
                })
            }),
            fractional_second_digits: self
                .date_time_option(resolved, "fractionalSecondDigits")
                .and_then(Value::as_number)
                .map(|digits| digits as u32),
            time_zone_name: self.date_time_text(resolved, "timeZoneName").map(|style| {
                let zone = self
                    .date_time_text(resolved, "timeZone")
                    .unwrap_or_else(|| DEFAULT_TIME_ZONE.into());
                time_zone_name_for(&style, &zone, fields)
            }),
        }
    }

    /// The zone name a `timeStyle` implies, unless the options already set one.
    fn apply_time_style_zone_name(
        &self,
        resolved: Value,
        style: &str,
        fields: &DateTimeFields,
        options: &mut DateTimePartOptions,
    ) {
        let time_zone_style = match style {
            "full" => Some("long"),
            "long" => Some("short"),
            _ => None,
        };
        if let Some(zone_style) = time_zone_style {
            let zone = self
                .date_time_text(resolved, "timeZone")
                .unwrap_or_else(|| DEFAULT_TIME_ZONE.into());
            options
                .time_zone_name
                .get_or_insert_with(|| time_zone_name_for(zone_style, &zone, fields));
        }
    }

    /// The hour, minute and second a Temporal instant or date-time shows by default.
    fn apply_temporal_time_defaults(
        &self,
        resolved: Value,
        fields: &DateTimeFields,
        options: &mut DateTimePartOptions,
    ) {
        let temporal_defaults = self
            .date_time_option(resolved, HiddenSlot::DateTimeFormatTemporalDefaults)
            .is_some_and(|value| value == Value::TRUE);
        if temporal_defaults
            && matches!(
                fields.temporal_kind,
                Some(TemporalKind::Instant | TemporalKind::PlainDateTime)
            )
        {
            options.hour = Some("numeric".into());
            options.minute = Some("2-digit".into());
            options.second = Some("2-digit".into());
        }
    }

    /// A plain date-time keeps only the date or only the time parts its style names.
    fn restrict_plain_date_time_parts(
        &self,
        resolved: Value,
        fields: &DateTimeFields,
        options: &mut DateTimePartOptions,
    ) {
        if fields.temporal_kind != Some(TemporalKind::PlainDateTime) {
            return;
        }
        let date_style = self.date_time_text(resolved, "dateStyle").is_some();
        let time_style = self.date_time_text(resolved, "timeStyle").is_some();
        if date_style && !time_style {
            clear_time_parts(options);
        } else if time_style && !date_style {
            clear_date_parts(options);
        }
    }

    /// The localized text of a formatted date and time's parts.
    fn localize_date_time_parts(
        &self,
        formatter: Value,
        parts: Vec<(String, String)>,
    ) -> Vec<(String, String)> {
        let resolved = self
            .date_time_slot(formatter, HiddenSlot::DateTimeFormatResolved)
            .unwrap_or(Value::UNDEFINED);
        let numbering = self
            .date_time_option(resolved, "numberingSystem")
            .and_then(|value| self.string_value(value))
            .unwrap_or_else(|| "latn".into());
        parts
            .into_iter()
            .map(|(kind, value)| {
                let value = if numbering == "arab" && kind == "literal" && value == "." {
                    "٫".into()
                } else {
                    quench_intl::localize_digits(value, &numbering)
                };
                (kind, value)
            })
            .collect()
    }

    fn format_intl_date_time(&self, formatter: Value, fields: DateTimeFields) -> String {
        let options = self.date_time_part_options(formatter, &fields);
        self.localize_date_time_parts(
            formatter,
            intl_datetime_parts::format_parts(&fields, &options),
        )
        .into_iter()
        .map(|(_, value)| value)
        .collect()
    }

    fn date_time_parts_for_fields(
        &self,
        formatter: Value,
        fields: &DateTimeFields,
    ) -> Vec<(String, String)> {
        let options = self.date_time_part_options(formatter, fields);
        self.localize_date_time_parts(
            formatter,
            intl_datetime_parts::format_parts(fields, &options),
        )
    }
}

/// Keeps only the date parts of a value, for a formatter whose style names no time.
fn clear_time_parts(options: &mut DateTimePartOptions) {
    options.hour = None;
    options.minute = None;
    options.second = None;
    options.day_period = None;
}

/// Keeps only the time parts of a value, for a formatter whose style names no date.
fn clear_date_parts(options: &mut DateTimePartOptions) {
    options.weekday = None;
    options.era = None;
    options.year = None;
    options.month = None;
    options.day = None;
}

/// The parts a Temporal kind has no use for are cleared from the part options.
fn restrict_temporal_kind_parts(fields: &DateTimeFields, options: &mut DateTimePartOptions) {
    match fields.temporal_kind {
        Some(TemporalKind::PlainDate) => restrict_to_date_parts(options),
        Some(TemporalKind::PlainMonthDay) => restrict_to_month_day_parts(options),
        Some(TemporalKind::PlainYearMonth) => restrict_to_year_month_parts(options),
        Some(TemporalKind::PlainTime) => restrict_to_time_parts(options),
        Some(TemporalKind::PlainDateTime | TemporalKind::Instant | TemporalKind::ZonedDateTime)
        | None => {}
    }
}

fn restrict_to_date_parts(options: &mut DateTimePartOptions) {
    clear_time_parts(options);
    options.time_zone_name = None;
}

fn restrict_to_month_day_parts(options: &mut DateTimePartOptions) {
    options.weekday = None;
    options.year = None;
    options.era = None;
    clear_time_parts(options);
}

fn restrict_to_year_month_parts(options: &mut DateTimePartOptions) {
    options.weekday = None;
    options.day = None;
    options.hour = None;
    options.minute = None;
    options.second = None;
    options.day_period = None;
}

fn restrict_to_time_parts(options: &mut DateTimePartOptions) {
    clear_date_parts(options);
    options.time_zone_name = None;
}

/// Whether no date or time part is set at all.
fn no_date_time_parts(options: &DateTimePartOptions) -> bool {
    options.year.is_none()
        && options.month.is_none()
        && options.day.is_none()
        && options.weekday.is_none()
        && options.hour.is_none()
        && options.minute.is_none()
        && options.second.is_none()
        && options.day_period.is_none()
}

/// When no part is set, a Temporal kind shows the components it is named for.
fn default_temporal_components(fields: &DateTimeFields, options: &mut DateTimePartOptions) {
    if !no_date_time_parts(options) {
        return;
    }
    match fields.temporal_kind {
        Some(TemporalKind::PlainTime) => {
            options.hour = Some("numeric".into());
            options.minute = Some("2-digit".into());
            options.second = Some("2-digit".into());
        }
        Some(TemporalKind::PlainMonthDay) => {
            options.month = Some("numeric".into());
            options.day = Some("numeric".into());
        }
        Some(TemporalKind::PlainYearMonth) => {
            options.year = Some("numeric".into());
            options.month = Some("numeric".into());
        }
        _ => {
            options.year = Some("numeric".into());
            options.month = Some("numeric".into());
            options.day = Some("numeric".into());
        }
    }
}
