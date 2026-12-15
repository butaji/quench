use std::ops::RangeInclusive;

use super::RelativeStyle;
use quench_temporal::OptionEnum;

const POLISH_FORM_ONE: usize = 0;
const POLISH_FORM_FEW: usize = 1;
const POLISH_FORM_MANY: usize = 2;
const POLISH_FEW_DIGITS: RangeInclusive<u64> = 2..=4;
const POLISH_TEENS: RangeInclusive<u64> = 12..=14;
const DECIMAL_DIGIT_MODULUS: u64 = 10;
const DECIMAL_TENS_MODULUS: u64 = 100;
const POLISH_YEAR_FORMS: [&str; 3] = ["rok", "lata", "lat"];
const POLISH_LONG_WORDS: &[(&str, [&str; 3])] = &[
    ("second", ["sekundę", "sekundy", "sekund"]),
    ("minute", ["minutę", "minuty", "minut"]),
    ("hour", ["godzinę", "godziny", "godzin"]),
    ("day", ["dzień", "dni", "dni"]),
    ("week", ["tydzień", "tygodnie", "tygodni"]),
    ("month", ["miesiąc", "miesiące", "miesięcy"]),
    ("quarter", ["kwartał", "kwartały", "kwartałów"]),
    ("year", POLISH_YEAR_FORMS),
];
const POLISH_SHORT_WORDS: &[(&str, &str, [&str; 3])] = &[
    ("second", "narrow", ["s", "s", "s"]),
    ("second", "", ["sek.", "sek.", "sek."]),
    ("minute", "", ["min", "min", "min"]),
    ("hour", "narrow", ["g.", "g.", "g."]),
    ("hour", "", ["godz.", "godz.", "godz."]),
    ("day", "", ["dzień", "dni", "dni"]),
    ("week", "", ["tydz.", "tyg.", "tyg."]),
    ("month", "", ["mies.", "mies.", "mies."]),
    ("quarter", "", ["kw.", "kw.", "kw."]),
    ("year", "", POLISH_YEAR_FORMS),
];
const POLISH_FRACTIONAL_YEAR: [&str; 3] = ["roku", "roku", "roku"];
/// The fractional forms of each unit, by `PolishStyle` index: narrow, short, long.
const POLISH_FRACTIONAL_WORDS: &[(&str, [&str; 3])] = &[
    ("second", ["s", "sek.", "sekundy"]),
    ("minute", ["min", "min", "minuty"]),
    ("hour", ["g.", "godz.", "godziny"]),
    ("day", ["dnia", "dnia", "dnia"]),
    ("week", ["tyg.", "tyg.", "tygodnia"]),
    ("month", ["mies.", "mies.", "miesiąca"]),
    ("quarter", ["kw.", "kw.", "kwartału"]),
    ("year", POLISH_FRACTIONAL_YEAR),
];

#[derive(Clone, Copy)]
enum PolishStyle {
    Narrow,
    Short,
    Long,
}

fn polish_style(style: RelativeStyle) -> PolishStyle {
    match style {
        RelativeStyle::Narrow => PolishStyle::Narrow,
        RelativeStyle::Short => PolishStyle::Short,
        RelativeStyle::Long => PolishStyle::Long,
    }
}

pub(super) fn polish_relative_plural(value: f64) -> usize {
    if value == 1.0 {
        return POLISH_FORM_ONE;
    }
    let integer = value as u64;
    if value.fract() == 0.0
        && POLISH_FEW_DIGITS.contains(&(integer % DECIMAL_DIGIT_MODULUS))
        && !POLISH_TEENS.contains(&(integer % DECIMAL_TENS_MODULUS))
    {
        POLISH_FORM_FEW
    } else {
        POLISH_FORM_MANY
    }
}

pub(super) fn polish_relative_word(unit: &str, style: RelativeStyle, plural: usize) -> &'static str {
    if style == RelativeStyle::Long {
        polish_long_word(unit, plural)
    } else {
        polish_short_word(unit, style, plural)
    }
}

fn polish_long_word(unit: &str, plural: usize) -> &'static str {
    let forms = POLISH_LONG_WORDS
        .iter()
        .find(|(name, _)| *name == unit)
        .map_or(POLISH_YEAR_FORMS, |(_, forms)| *forms);
    forms[plural]
}

fn polish_short_word(unit: &str, style: RelativeStyle, plural: usize) -> &'static str {
    POLISH_SHORT_WORDS
        .iter()
        .find(|(name, row_style, _)| {
            *name == unit && (*row_style == style.name() || row_style.is_empty())
        })
        .map_or("", |(_, _, forms)| forms[plural])
}

pub(super) fn polish_relative_fractional_word(unit: &str, style: RelativeStyle) -> &'static str {
    let forms = POLISH_FRACTIONAL_WORDS
        .iter()
        .find(|(name, _)| *name == unit)
        .map_or(POLISH_FRACTIONAL_YEAR, |(_, forms)| *forms);
    forms[polish_style(style) as usize]
}
