use super::*;

const SUBUNIT_COUNT: usize = 3;
const PADDED_NUMBER_WIDTH: usize = 2;
const SUBUNIT_DIVISORS: &[(usize, usize, i128)] = &[
    (FRACTION_DIGITS_SECONDS, 1, 1_000_000),
    (FRACTION_DIGITS_SECONDS, 2, 1_000),
    (FRACTION_DIGITS_SECONDS, 3, 1),
    (FRACTION_DIGITS_MILLISECONDS, 1, 1_000),
    (FRACTION_DIGITS_MILLISECONDS, 2, 1),
    (FRACTION_DIGITS_MICROSECONDS, 1, 1),
];

pub(super) fn format_duration_parts(
    options: &DurationFormatOptions,
    fields: [f64; 10],
) -> Vec<DurationPart> {
    if options.style == DurationStyle::Digital {
        return digital_duration_parts(options, fields);
    }
    let negative = fields.iter().any(|value| *value < 0.0);
    let mut groups: Vec<Vec<DurationPart>> = Vec::new();
    let mut need_separator = false;
    let mut show_negative = negative;
    for (index, (&unit, raw)) in DURATION_FIELDS.iter().zip(fields).enumerate() {
        let unit_style = options.units[index];
        let (number, combined) = unit_number(options, fields, index);
        if is_omitted_unit(options, fields, index, (raw, &number), need_separator) {
            continue;
        }
        start_unit_group(&mut groups, need_separator, unit.trim_end_matches('s'));
        let signed = show_negative && negative;
        show_negative = false;
        let group = groups.last_mut().expect("duration group was just created");
        push_unit_number(
            group,
            options,
            (unit, unit_style),
            (raw, &number),
            (need_separator, signed),
        );
        need_separator = unit_style.is_numeric();
        if combined {
            break;
        }
    }
    join_unit_groups(groups, options)
}

/// The unit's number text, folding the sub-second units into this unit when they follow.
fn unit_number(options: &DurationFormatOptions, fields: [f64; 10], index: usize) -> (String, bool) {
    let unit = DURATION_FIELDS[index];
    if combines_subseconds(options, index, unit) {
        let exponent = subsecond_exponent(unit);
        let number = duration_fraction(fields, index, exponent, options.fractional_digits);
        (number, true)
    } else {
        (fields[index].to_string(), false)
    }
}

fn is_omitted_unit(
    options: &DurationFormatOptions,
    fields: [f64; 10],
    index: usize,
    (raw, number): (f64, &str),
    need_separator: bool,
) -> bool {
    raw == 0.0
        && !number.contains('.')
        && options.displays[index] == DurationDisplay::Auto
        && !display_required(options, fields, DURATION_FIELDS[index], need_separator)
}

fn join_unit_groups(
    groups: Vec<Vec<DurationPart>>,
    options: &DurationFormatOptions,
) -> Vec<DurationPart> {
    let mut parts = Vec::new();
    let group_count = groups.len();
    for (index, group) in groups.into_iter().enumerate() {
        if index > 0 {
            parts.push(DurationPart {
                kind: "literal",
                value: crate::intl_list_format::list_separator(
                    index,
                    group_count,
                    &options.locale,
                    ListType::Unit,
                    options.style.list_style(),
                )
                .into(),
                unit: None,
            });
        }
        parts.extend(group);
    }
    parts
}

fn combines_subseconds(options: &DurationFormatOptions, index: usize, unit: &str) -> bool {
    matches!(unit, "seconds" | "milliseconds" | "microseconds")
        && options
            .units
            .get(index + 1)
            .is_some_and(|style| *style == DurationUnitStyle::Numeric)
}

fn subsecond_exponent(unit: &str) -> usize {
    match unit {
        "seconds" => FRACTION_DIGITS_SECONDS,
        "milliseconds" => FRACTION_DIGITS_MILLISECONDS,
        _ => FRACTION_DIGITS_MICROSECONDS,
    }
}

fn display_required(
    options: &DurationFormatOptions,
    fields: [f64; 10],
    unit: &str,
    need_separator: bool,
) -> bool {
    need_separator
        && ((unit == "minutes"
            && (options.displays[SECONDS_INDEX..]
                .iter()
                .any(|display| *display == DurationDisplay::Always)
                || fields[SECONDS_INDEX..].iter().any(|value| *value != 0.0)))
            || (unit == "seconds"
                && fields[SUBSECOND_START_INDEX..]
                    .iter()
                    .any(|value| *value != 0.0)))
}

fn start_unit_group(
    groups: &mut Vec<Vec<DurationPart>>,
    need_separator: bool,
    unit_name: &'static str,
) {
    if !need_separator {
        groups.push(Vec::new());
    } else if let Some(group) = groups.last_mut() {
        group.push(DurationPart {
            kind: "literal",
            value: ":".into(),
            unit: Some(unit_name),
        });
    }
}

fn push_unit_number(
    group: &mut Vec<DurationPart>,
    options: &DurationFormatOptions,
    (unit, unit_style): (&'static str, DurationUnitStyle),
    (raw, number): (f64, &str),
    (need_separator, signed): (bool, bool),
) {
    let unit_name = unit.trim_end_matches('s');
    let unsigned = number.trim_start_matches('-');
    let (integer, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let pad = unit_style == DurationUnitStyle::TwoDigit || (unit == "seconds" && need_separator);
    if signed {
        group.push(DurationPart {
            kind: "minusSign",
            value: "-".into(),
            unit: Some(unit_name),
        });
    }
    let padding = padded_integer(integer, pad, signed);
    group.push(DurationPart {
        kind: "integer",
        value: localize_duration_number(&padding, &options.numbering_system),
        unit: Some(unit_name),
    });
    push_fraction_parts(group, options, fraction, unit_name);
    if !unit_style.is_numeric() {
        push_unit_label(group, unit, unit_style.label_display(), raw, unit_name);
    }
}

fn push_fraction_parts(
    group: &mut Vec<DurationPart>,
    options: &DurationFormatOptions,
    fraction: &str,
    unit_name: &'static str,
) {
    if fraction.is_empty() {
        return;
    }
    group.push(DurationPart {
        kind: "decimal",
        value: ".".into(),
        unit: Some(unit_name),
    });
    group.push(DurationPart {
        kind: "fraction",
        value: localize_duration_number(fraction, &options.numbering_system),
        unit: Some(unit_name),
    });
}

fn push_unit_label(
    group: &mut Vec<DurationPart>,
    unit: &str,
    label_display: UnitDisplay,
    raw: f64,
    unit_name: &'static str,
) {
    if label_display != UnitDisplay::Narrow {
        group.push(DurationPart {
            kind: "literal",
            value: " ".into(),
            unit: Some(unit_name),
        });
    }
    group.push(DurationPart {
        kind: "unit",
        value: duration_unit_label(unit, label_display, raw.abs()),
        unit: Some(unit_name),
    });
}

fn padded_integer(integer: &str, pad: bool, signed: bool) -> String {
    let digits = integer.trim_start_matches('-');
    if pad && digits.len() < PADDED_NUMBER_WIDTH {
        format!("{}0{digits}", if signed { "-" } else { "" })
    } else {
        integer.to_owned()
    }
}

fn digital_duration_parts(options: &DurationFormatOptions, fields: [f64; 10]) -> Vec<DurationPart> {
    let negative = fields.iter().any(|value| *value < 0.0);
    let hours = fields[HOURS_INDEX].abs();
    let minutes = fields[MINUTES_INDEX].abs();
    let seconds = duration_fraction(
        fields,
        SECONDS_INDEX,
        FRACTION_DIGITS_SECONDS,
        options.fractional_digits,
    );
    let show_hours = options.displays[HOURS_INDEX] == DurationDisplay::Always || hours != 0.0;
    let mut parts = digital_date_parts(options, fields);
    let has_prefix = !parts.is_empty();
    let clock_start = parts.len();
    push_digital_clock(&mut parts, options, (hours, minutes, &seconds), show_hours);
    if has_prefix {
        parts.insert(
            clock_start,
            DurationPart {
                kind: "literal",
                value: ", ".into(),
                unit: None,
            },
        );
    }
    if negative && let Some(first) = parts.iter().position(|part| part.kind == "integer") {
        let unit = parts[first].unit;
        parts.insert(
            first,
            DurationPart {
                kind: "minusSign",
                value: "-".into(),
                unit,
            },
        );
    }
    parts
}

fn digital_date_parts(options: &DurationFormatOptions, fields: [f64; 10]) -> Vec<DurationPart> {
    let mut parts = Vec::new();
    for (index, field) in fields.iter().enumerate().take(HOURS_INDEX) {
        let value = field.abs();
        if value == 0.0 && options.displays[index] == DurationDisplay::Auto {
            continue;
        }
        if !parts.is_empty() {
            parts.push(DurationPart {
                kind: "literal",
                value: ", ".into(),
                unit: None,
            });
        }
        push_digital_date_unit(&mut parts, options, index, value);
    }
    parts
}

fn push_digital_date_unit(
    parts: &mut Vec<DurationPart>,
    options: &DurationFormatOptions,
    index: usize,
    value: f64,
) {
    let number = if index == DAYS_INDEX {
        crate::intl_number::group_decimal_integer(&value.to_string())
    } else {
        value.to_string()
    };
    let unit_name = DURATION_FIELDS[index].trim_end_matches('s');
    parts.push(DurationPart {
        kind: "integer",
        value: number,
        unit: Some(unit_name),
    });
    parts.push(DurationPart {
        kind: "literal",
        value: " ".into(),
        unit: Some(unit_name),
    });
    let label = if index == DAYS_INDEX && value != 1.0 {
        "days".into()
    } else {
        duration_unit_label(
            DURATION_FIELDS[index],
            options.units[index].label_display(),
            value,
        )
    };
    parts.push(DurationPart {
        kind: "unit",
        value: label,
        unit: Some(unit_name),
    });
}

fn push_digital_clock(
    parts: &mut Vec<DurationPart>,
    options: &DurationFormatOptions,
    (hours, minutes, seconds): (f64, f64, &str),
    show_hours: bool,
) {
    let numbering = &options.numbering_system;
    if show_hours {
        push_duration_number(parts, hours, "hour", false, numbering);
        parts.push(DurationPart {
            kind: "literal",
            value: ":".into(),
            unit: None,
        });
    }
    push_duration_number(parts, minutes, "minute", true, numbering);
    parts.push(DurationPart {
        kind: "literal",
        value: ":".into(),
        unit: None,
    });
    let (seconds_integer, seconds_fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
    push_duration_text(parts, seconds_integer, "second", true, numbering);
    if !seconds_fraction.is_empty() {
        parts.push(DurationPart {
            kind: "decimal",
            value: ".".into(),
            unit: Some("second"),
        });
        parts.push(DurationPart {
            kind: "fraction",
            value: localize_duration_number(seconds_fraction, numbering),
            unit: Some("second"),
        });
    }
}

fn duration_fraction(
    fields: [f64; 10],
    index: usize,
    exponent: usize,
    digits: Option<usize>,
) -> String {
    let mut fraction = 0i128;
    for offset in 1..=SUBUNIT_COUNT {
        if let Some(subunit) = fields.get(index + offset)
            && let Some(divisor) = subunit_divisor(exponent, offset)
        {
            fraction += *subunit as i128 * divisor;
        }
    }
    let whole = fields[index] as i128;
    let scale = i128::from(DECIMAL_RADIX).pow(exponent as u32);
    let value = whole * scale + fraction;
    let sign = if value < 0 { "-" } else { "" };
    let absolute = value.saturating_abs();
    let integer = (absolute / scale).to_string();
    let raw_fraction = format!("{:0width$}", absolute % scale, width = exponent);
    let digit_limit = digits.unwrap_or(exponent).min(exponent);
    let mut fractional = raw_fraction[..digit_limit].to_owned();
    if digits.is_none() {
        while fractional.ends_with('0') {
            fractional.pop();
        }
    }
    if fractional.is_empty() {
        format!("{sign}{integer}")
    } else {
        format!("{sign}{integer}.{fractional}")
    }
}

fn subunit_divisor(exponent: usize, offset: usize) -> Option<i128> {
    SUBUNIT_DIVISORS
        .iter()
        .find(|(digits, step, _)| *digits == exponent && *step == offset)
        .map(|(_, _, divisor)| *divisor)
}

fn push_duration_number(
    parts: &mut Vec<DurationPart>,
    value: f64,
    unit: &'static str,
    pad: bool,
    numbering: &str,
) {
    push_duration_text(parts, &value.to_string(), unit, pad, numbering);
}

fn push_duration_text(
    parts: &mut Vec<DurationPart>,
    value: &str,
    unit: &'static str,
    pad: bool,
    numbering: &str,
) {
    let absolute = value.trim_start_matches('-');
    let padded = if pad && absolute.len() < PADDED_NUMBER_WIDTH {
        format!("0{absolute}")
    } else {
        absolute.to_owned()
    };
    parts.push(DurationPart {
        kind: "integer",
        value: localize_duration_number(&padded, numbering),
        unit: Some(unit),
    });
}

/// A duration unit's label; duration units are the plural measure units.
fn duration_unit_label(unit: &str, style: UnitDisplay, value: f64) -> String {
    let unit = unit.strip_suffix('s').unwrap_or(unit);
    let label = crate::intl_number::unit_label(unit, style, value == 1.0);
    label
        .unwrap_or_else(|| unreachable!("{unit} is a duration unit"))
        .into()
}

fn localize_duration_number(value: &str, numbering: &str) -> String {
    quench_intl::localize_digits(value.into(), numbering)
}
