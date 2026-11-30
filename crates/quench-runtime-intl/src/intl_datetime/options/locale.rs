use super::*;

/// The hour cycle a formatter resolves to, from `hour12`, the `hourCycle` option, the locale's
/// `hc` key, and the locale's default.
pub(crate) fn hour_cycle_for<'a>(
    locale: &str,
    hour12: Option<bool>,
    option_cycle: Option<&'a str>,
    extension_cycle: Option<&'a str>,
) -> &'a str {
    if let Some(hour12) = hour12 {
        if !hour12 {
            "h23"
        } else if locale.starts_with("ja") {
            "h11"
        } else {
            "h12"
        }
    } else if let Some(cycle) = option_cycle {
        cycle
    } else if let Some(cycle) = extension_cycle {
        cycle
    } else if locale.starts_with("ja") {
        "h11"
    } else if locale.starts_with("en") {
        "h12"
    } else {
        "h23"
    }
}

pub(crate) fn locale_unicode_value(locale: &str, key: &str) -> Option<String> {
    quench_intl::unicode_extension_value(locale, key)
}

pub(crate) fn remove_locale_unicode_key(locale: &str, key: &str) -> String {
    let Some((base, extension)) = locale.split_once("-u-") else {
        return locale.to_string();
    };
    let parts = extension.split('-').collect::<Vec<_>>();
    let mut retained = Vec::new();
    let mut position = 0;
    while position < parts.len() {
        let start = position;
        position += 1;
        while position < parts.len() && parts[position].len() != DATE_TIME_UNICODE_KEY_LENGTH {
            position += 1;
        }
        if parts[start] != key {
            retained.extend_from_slice(&parts[start..position]);
        }
    }
    if retained.is_empty() {
        base.to_string()
    } else {
        format!("{base}-u-{}", retained.join("-"))
    }
}
