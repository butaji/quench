use super::*;

const RELATIVE_PARTS_MAX_FRACTION_DIGITS: usize = 3;
const THOUSANDS_GROUP_LENGTH: usize = 3;
const POLISH_UNGROUPED_LIMIT: f64 = 10_000.0;

pub(super) fn relative_number(value: f64, locale: &str) -> String {
    let mut text = format!("{value:.RELATIVE_PARTS_MAX_FRACTION_DIGITS$}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    let (integer, fraction) = text
        .split_once('.')
        .map_or((text.as_str(), None), |(integer, fraction)| {
            (integer, Some(fraction))
        });
    let mut grouped = String::new();
    for (index, digit) in integer.chars().enumerate() {
        if index > 0 && (integer.len() - index).is_multiple_of(THOUSANDS_GROUP_LENGTH) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    if let Some(fraction) = fraction {
        grouped.push('.');
        grouped.push_str(fraction);
    }
    if locale.starts_with("pl") {
        let grouped = grouped.replace(',', "\u{a0}").replace('.', ",");
        if value < POLISH_UNGROUPED_LIMIT {
            grouped.replace('\u{a0}', "")
        } else {
            grouped
        }
    } else {
        grouped
    }
}

pub(super) fn relative_number_parts(
    text: &str,
    locale: &str,
    numbering_system: &str,
) -> Vec<RelativeTimePart> {
    let text = quench_intl::localize_digits(text.to_owned(), numbering_system);
    let mut parts = Vec::new();
    let mut digits = String::new();
    let mut fractional = false;
    for character in text.chars() {
        if character.is_ascii_digit() || (character.is_alphanumeric() && !character.is_ascii()) {
            digits.push(character);
            continue;
        }
        flush_relative_digits(&mut parts, &mut digits, fractional);
        match separator_kind(character, locale) {
            Some(kind) => {
                fractional |= kind == "decimal";
                parts.push(RelativeTimePart {
                    kind,
                    value: character.to_string(),
                    unit: false,
                });
            }
            None => parts.push(RelativeTimePart {
                kind: "integer",
                value: character.to_string(),
                unit: true,
            }),
        }
    }
    flush_relative_digits(&mut parts, &mut digits, fractional);
    for part in &mut parts {
        part.unit = true;
    }
    parts
}

fn separator_kind(character: char, locale: &str) -> Option<&'static str> {
    let polish = locale.starts_with("pl");
    match character {
        '\u{a0}' => Some("group"),
        ',' if !polish => Some("group"),
        '.' | ',' => Some("decimal"),
        _ => None,
    }
}

fn flush_relative_digits(parts: &mut Vec<RelativeTimePart>, digits: &mut String, fractional: bool) {
    if digits.is_empty() {
        return;
    }
    parts.push(RelativeTimePart {
        kind: if fractional { "fraction" } else { "integer" },
        value: std::mem::take(digits),
        unit: true,
    });
}
