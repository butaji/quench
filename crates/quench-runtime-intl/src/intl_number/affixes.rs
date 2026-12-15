use super::digits::uses_comma_decimal;
use super::{CompactDisplay, CurrencyDisplay, CurrencySign, UnitDisplay};

/// The power of ten a thousand is.
const THOUSAND_MAGNITUDE: i32 = 3;
/// The power of ten a lakh is.
const LAKH_MAGNITUDE: i32 = 5;
/// The power of ten a ten-thousand is.
const TEN_THOUSAND_MAGNITUDE: i32 = 4;
/// The power of ten a million is.
const MILLION_MAGNITUDE: i32 = 6;
/// The power of ten a hundred million is.
const HUNDRED_MILLION_MAGNITUDE: i32 = 8;
/// The power of ten a billion is.
const BILLION_MAGNITUDE: i32 = 9;

/// The magnitudes compact notation abbreviates, largest first, by locale family.
const INDIAN_COMPACT_SCALES: &[i32] = &[LAKH_MAGNITUDE, THOUSAND_MAGNITUDE];
const EAST_ASIAN_COMPACT_SCALES: &[i32] = &[HUNDRED_MILLION_MAGNITUDE, TEN_THOUSAND_MAGNITUDE];
const KOREAN_COMPACT_SCALES: &[i32] = &[
    HUNDRED_MILLION_MAGNITUDE,
    TEN_THOUSAND_MAGNITUDE,
    THOUSAND_MAGNITUDE,
];
const GERMAN_LONG_COMPACT_SCALES: &[i32] = &[MILLION_MAGNITUDE, THOUSAND_MAGNITUDE];
const GERMAN_COMPACT_SCALES: &[i32] = &[MILLION_MAGNITUDE];
const DEFAULT_COMPACT_SCALES: &[i32] = &[BILLION_MAGNITUDE, MILLION_MAGNITUDE, THOUSAND_MAGNITUDE];

pub(crate) fn valid_number_unit(unit: &str) -> bool {
    let (numerator, denominator) = unit
        .split_once("-per-")
        .map_or((unit, None), |(numerator, denominator)| {
            (numerator, Some(denominator))
        });
    quench_intl::UNITS.contains(&numerator)
        && denominator.is_none_or(|value| quench_intl::UNITS.contains(&value))
}

/// The locale families whose compact notation has its own scales and suffixes, by the locale
/// prefix that names them. The first prefix a locale starts with decides its family.
#[derive(Clone, Copy, PartialEq)]
enum CompactFamily {
    IndianEnglish,
    EastAsian,
    Korean,
    German,
    Default,
}

const COMPACT_FAMILY_PREFIXES: &[(&str, CompactFamily)] = &[
    ("en-IN", CompactFamily::IndianEnglish),
    ("ja", CompactFamily::EastAsian),
    ("zh", CompactFamily::EastAsian),
    ("ko", CompactFamily::Korean),
    ("de", CompactFamily::German),
];

fn compact_family(locale: &str) -> CompactFamily {
    COMPACT_FAMILY_PREFIXES
        .iter()
        .find(|(prefix, _)| locale.starts_with(prefix))
        .map_or(CompactFamily::Default, |(_, family)| *family)
}

fn compact_scales(locale: &str, display: CompactDisplay) -> &'static [i32] {
    match compact_family(locale) {
        CompactFamily::IndianEnglish => INDIAN_COMPACT_SCALES,
        CompactFamily::EastAsian => EAST_ASIAN_COMPACT_SCALES,
        CompactFamily::Korean => KOREAN_COMPACT_SCALES,
        CompactFamily::German if display == CompactDisplay::Long => GERMAN_LONG_COMPACT_SCALES,
        CompactFamily::German => GERMAN_COMPACT_SCALES,
        CompactFamily::Default => DEFAULT_COMPACT_SCALES,
    }
}

pub(crate) fn compact_scale(value: f64, locale: &str, display: CompactDisplay) -> i32 {
    if value == 0.0 || !value.is_finite() {
        return 0;
    }
    let magnitude = value.log10().floor() as i32;
    compact_scales(locale, display)
        .iter()
        .copied()
        .find(|scale| magnitude >= *scale)
        .unwrap_or(0)
}

pub(crate) fn compact_suffix(
    magnitude: i32,
    locale: &str,
    display: CompactDisplay,
) -> &'static str {
    match compact_family(locale) {
        CompactFamily::EastAsian => {
            east_asian_compact_suffix(magnitude, locale.starts_with("zh-TW"))
        }
        CompactFamily::Korean => korean_compact_suffix(magnitude),
        CompactFamily::German => german_compact_suffix(magnitude, display),
        family => {
            english_compact_suffix(magnitude, display, family == CompactFamily::IndianEnglish)
        }
    }
}

fn east_asian_compact_suffix(magnitude: i32, traditional: bool) -> &'static str {
    match (magnitude, traditional) {
        (HUNDRED_MILLION_MAGNITUDE, _) => "億",
        (TEN_THOUSAND_MAGNITUDE, true) => "萬",
        (TEN_THOUSAND_MAGNITUDE, false) => "万",
        _ => "",
    }
}

fn korean_compact_suffix(magnitude: i32) -> &'static str {
    match magnitude {
        HUNDRED_MILLION_MAGNITUDE => "억",
        TEN_THOUSAND_MAGNITUDE => "만",
        THOUSAND_MAGNITUDE => "천",
        _ => "",
    }
}

fn german_compact_suffix(magnitude: i32, display: CompactDisplay) -> &'static str {
    match (magnitude, display) {
        (MILLION_MAGNITUDE, CompactDisplay::Long) => " Millionen",
        (THOUSAND_MAGNITUDE, CompactDisplay::Long) => " Tausend",
        (MILLION_MAGNITUDE, CompactDisplay::Short) => " Mio.",
        _ => "",
    }
}

fn english_compact_suffix(magnitude: i32, display: CompactDisplay, indian: bool) -> &'static str {
    match (magnitude, display, indian) {
        (BILLION_MAGNITUDE, CompactDisplay::Long, _) => " billion",
        (MILLION_MAGNITUDE, CompactDisplay::Long, _) => " million",
        (THOUSAND_MAGNITUDE, CompactDisplay::Long, _) => " thousand",
        (LAKH_MAGNITUDE, CompactDisplay::Long | CompactDisplay::Short, true) => "L",
        (BILLION_MAGNITUDE, CompactDisplay::Short, _) => "B",
        (MILLION_MAGNITUDE, CompactDisplay::Short, _) => "M",
        (THOUSAND_MAGNITUDE, CompactDisplay::Short, _) => "K",
        _ => "",
    }
}

pub(crate) fn number_currency_symbol(
    currency: &str,
    display: CurrencyDisplay,
    locale: &str,
) -> String {
    if matches!(display, CurrencyDisplay::Code | CurrencyDisplay::Name) {
        return currency.to_owned();
    }
    if (locale.starts_with("ko") || locale.starts_with("zh")) && currency == "USD" {
        return "US$".into();
    }
    currency_glyph(currency).to_owned()
}

fn currency_glyph(currency: &str) -> &str {
    match currency {
        "USD" => "$",
        "EUR" => "€",
        "JPY" | "CNY" => "¥",
        "GBP" => "£",
        "INR" => "₹",
        "RUB" => "₽",
        "KRW" => "₩",
        other => other,
    }
}

pub(crate) fn shared_prefix_before_number(first: &str, second: &str) -> String {
    let first_end = first
        .find(|character: char| character.is_numeric())
        .unwrap_or(first.len());
    let second_end = second
        .find(|character: char| character.is_numeric())
        .unwrap_or(second.len());
    first[..first_end]
        .chars()
        .zip(second[..second_end].chars())
        .take_while(|(left, right)| left == right)
        .map(|(character, _)| character)
        .collect()
}

pub(crate) fn shared_currency_suffix(first: &str, second: &str, currency: &str) -> String {
    if !first.ends_with(currency) || !second.ends_with(currency) {
        return String::new();
    }
    let first_prefix = first.strip_suffix(currency).unwrap_or(first);
    let second_prefix = second.strip_suffix(currency).unwrap_or(second);
    if first_prefix.ends_with('\u{a0}') && second_prefix.ends_with('\u{a0}') {
        format!("\u{a0}{currency}")
    } else {
        currency.to_owned()
    }
}

pub(crate) fn format_number_currency(
    text: &str,
    currency: Option<&str>,
    display: CurrencyDisplay,
    locale: &str,
    currency_sign: CurrencySign,
) -> String {
    let (sign, value) = text.strip_prefix('-').map_or_else(
        || {
            text.strip_prefix('+')
                .map_or(("", text), |rest| ("+", rest))
        },
        |rest| ("-", rest),
    );
    let plain_decimal_locale = uses_comma_decimal(locale);
    let value = value.to_owned();
    let symbol = number_currency_symbol(currency.unwrap_or("USD"), display, locale);
    let formatted = if plain_decimal_locale {
        format!("{value}\u{a0}{symbol}")
    } else {
        format!("{symbol}{value}")
    };
    if sign == "-" && currency_sign == CurrencySign::Accounting && !locale.starts_with("de") {
        format!("({formatted})")
    } else {
        format!("{sign}{formatted}")
    }
}

/// English labels of a measure unit: the long form (singular, plural), the short form
/// (singular, plural) and the narrow form.
pub(crate) struct UnitLabel {
    unit: &'static str,
    long: [&'static str; 2],
    short: [&'static str; 2],
    narrow: &'static str,
}

/// The units `Intl.NumberFormat` and `Intl.DurationFormat` label, by singular unit name.
pub(crate) const UNIT_LABELS: &[UnitLabel] = &[
    UnitLabel {
        unit: "year",
        long: ["year", "years"],
        short: ["yr", "yr"],
        narrow: "y",
    },
    UnitLabel {
        unit: "month",
        long: ["month", "months"],
        short: ["mo", "mo"],
        narrow: "m",
    },
    UnitLabel {
        unit: "week",
        long: ["week", "weeks"],
        short: ["wk", "wk"],
        narrow: "w",
    },
    UnitLabel {
        unit: "day",
        long: ["day", "days"],
        short: ["day", "days"],
        narrow: "d",
    },
    UnitLabel {
        unit: "hour",
        long: ["hour", "hours"],
        short: ["hr", "hr"],
        narrow: "h",
    },
    UnitLabel {
        unit: "minute",
        long: ["minute", "minutes"],
        short: ["min", "min"],
        narrow: "m",
    },
    UnitLabel {
        unit: "second",
        long: ["second", "seconds"],
        short: ["sec", "sec"],
        narrow: "s",
    },
    UnitLabel {
        unit: "millisecond",
        long: ["millisecond", "milliseconds"],
        short: ["ms", "ms"],
        narrow: "ms",
    },
    UnitLabel {
        unit: "microsecond",
        long: ["microsecond", "microseconds"],
        short: ["μs", "μs"],
        narrow: "μs",
    },
    UnitLabel {
        unit: "nanosecond",
        long: ["nanosecond", "nanoseconds"],
        short: ["ns", "ns"],
        narrow: "ns",
    },
    UnitLabel {
        unit: "kilometer-per-hour",
        long: ["kilometers per hour", "kilometers per hour"],
        short: ["km/h", "km/h"],
        narrow: "km/h",
    },
];

/// The English label of `unit` in `display` style, if the unit has one.
pub(crate) fn unit_label(unit: &str, display: UnitDisplay, singular: bool) -> Option<&'static str> {
    let label = UNIT_LABELS.iter().find(|label| label.unit == unit)?;
    let number = usize::from(!singular);
    Some(match display {
        UnitDisplay::Long => label.long[number],
        UnitDisplay::Narrow => label.narrow,
        UnitDisplay::Short => label.short[number],
    })
}

fn format_number_unit(unit: &str, display: UnitDisplay, value: f64) -> String {
    unit_label(unit, display, value.abs() == 1.0)
        .unwrap_or(unit)
        .into()
}

pub(crate) fn format_number_unit_locale(
    text: &str,
    unit: &str,
    display: UnitDisplay,
    locale: &str,
) -> String {
    if unit == "percent" {
        return format!("{text}%");
    }
    if unit == "kilometer-per-hour" {
        let (prefix, suffix) = kilometer_per_hour_affixes(display, locale);
        return format!("{prefix}{text}{suffix}");
    }
    let number = text
        .trim_start_matches(['-', '+'])
        .trim_end_matches(|character: char| {
            !character.is_ascii_digit() && character != '.' && character != ','
        });
    let value = number.parse::<f64>().unwrap_or_default();
    let label = format_number_unit(unit, display, value);
    if display == UnitDisplay::Narrow {
        format!("{text}{label}")
    } else {
        format!("{text} {label}")
    }
}

/// The prefix and suffix a kilometers-per-hour figure takes in `locale` and `display`.
fn kilometer_per_hour_affixes(display: UnitDisplay, locale: &str) -> (&'static str, &'static str) {
    kilometer_per_hour_localized(display, locale)
        .unwrap_or_else(|| kilometer_per_hour_english(display))
}

fn kilometer_per_hour_localized(
    display: UnitDisplay,
    locale: &str,
) -> Option<(&'static str, &'static str)> {
    if locale.starts_with("ja") && display == UnitDisplay::Long {
        return Some(("時速 ", " キロメートル"));
    }
    if locale.starts_with("zh-TW") {
        return Some(match display {
            UnitDisplay::Long => ("每小時 ", " 公里"),
            UnitDisplay::Narrow => ("", "公里/小時"),
            UnitDisplay::Short => ("", " 公里/小時"),
        });
    }
    if locale.starts_with("ko") {
        return Some(if display == UnitDisplay::Long {
            ("시속 ", "킬로미터")
        } else {
            ("", "km/h")
        });
    }
    if locale.starts_with("de") {
        return Some(if display == UnitDisplay::Long {
            ("", " Kilometer pro Stunde")
        } else {
            ("", " km/h")
        });
    }
    None
}

fn kilometer_per_hour_english(display: UnitDisplay) -> (&'static str, &'static str) {
    match display {
        UnitDisplay::Long => ("", " kilometers per hour"),
        UnitDisplay::Narrow => ("", "km/h"),
        UnitDisplay::Short => ("", " km/h"),
    }
}
