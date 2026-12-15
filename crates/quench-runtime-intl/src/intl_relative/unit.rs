use super::RelativeStyle;

const AUTO_PREVIOUS_OFFSET: f64 = -1.0;
const AUTO_PHRASES: &[(&str, [&str; 3])] = &[
    ("day", ["yesterday", "today", "tomorrow"]),
    ("year", ["last year", "this year", "next year"]),
    ("quarter", ["last quarter", "this quarter", "next quarter"]),
    ("month", ["last month", "this month", "next month"]),
    ("week", ["last week", "this week", "next week"]),
];
const ZERO_OFFSET_AUTO_PHRASES: &[(&str, &str)] = &[
    ("hour", "this hour"),
    ("minute", "this minute"),
    ("second", "now"),
];
const RELATIVE_UNIT_WORDS: &[(&str, [&str; 2], [&str; 2])] = &[
    ("second", ["second", "seconds"], ["sec.", "sec."]),
    ("minute", ["minute", "minutes"], ["min.", "min."]),
    ("hour", ["hour", "hours"], ["hr.", "hr."]),
    ("day", ["day", "days"], ["day", "days"]),
    ("week", ["week", "weeks"], ["wk.", "wk."]),
    ("month", ["month", "months"], ["mo.", "mo."]),
    ("quarter", ["quarter", "quarters"], ["qtr.", "qtrs."]),
    ("year", ["year", "years"], ["yr.", "yr."]),
];

pub(super) fn normalize_relative_unit(unit: &str) -> Option<&'static str> {
    match unit {
        "second" | "seconds" => Some("second"),
        "minute" | "minutes" => Some("minute"),
        "hour" | "hours" => Some("hour"),
        "day" | "days" => Some("day"),
        "week" | "weeks" => Some("week"),
        "month" | "months" => Some("month"),
        "quarter" | "quarters" => Some("quarter"),
        "year" | "years" => Some("year"),
        _ => None,
    }
}

pub(super) fn relative_time_auto_phrase(value: f64, unit: &str) -> Option<&'static str> {
    if let Some((_, phrases)) = AUTO_PHRASES.iter().find(|(name, _)| *name == unit) {
        return auto_offset_index(value).map(|index| phrases[index]);
    }
    if value != 0.0 {
        return None;
    }
    ZERO_OFFSET_AUTO_PHRASES
        .iter()
        .find(|(name, _)| *name == unit)
        .map(|(_, phrase)| *phrase)
}

fn auto_offset_index(value: f64) -> Option<usize> {
    [AUTO_PREVIOUS_OFFSET, 0.0, 1.0]
        .iter()
        .position(|offset| *offset == value)
}

pub(super) fn relative_unit_word(unit: &str, style: RelativeStyle, plural: bool) -> &'static str {
    let Some((_, long, short)) = RELATIVE_UNIT_WORDS
        .iter()
        .find(|(name, _, _)| *name == unit)
    else {
        return "";
    };
    let forms = if style == RelativeStyle::Long { long } else { short };
    forms[usize::from(plural)]
}
