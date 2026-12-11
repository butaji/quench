use super::*;
use EraYearRule::{Mirror, Same, Shift};

#[derive(Clone, Copy)]
enum EraYearRule {
    /// The era year is the calendar year.
    Same,
    /// The era counts backward from its origin.
    Mirror,
    /// The era's first year sits at a fixed offset from the calendar year.
    Shift(i32),
}

impl EraYearRule {
    fn apply(self, year: i32) -> i32 {
        match self {
            Self::Same => year,
            Self::Mirror => 1 - year,
            Self::Shift(offset) => year + offset,
        }
    }
}

/// Calendar and era name to the rule that turns an era year into a calendar year.
const ERA_YEAR_RULES: &[(&str, &str, EraYearRule)] = &[
    ("buddhist", "be", Same),
    ("coptic", "am", Same),
    ("ethioaa", "aa", Same),
    ("ethiopic", "aa", Shift(-ETHIOPIC_AMETE_ALEM_YEAR_OFFSET)),
    ("ethiopic", "am", Same),
    ("gregory", "ad", Same),
    ("gregory", "ce", Same),
    ("gregory", "bc", Mirror),
    ("gregory", "bce", Mirror),
    ("hebrew", "am", Same),
    ("indian", "shaka", Same),
    ("islamic-civil", "ah", Same),
    ("islamic-civil", "bh", Mirror),
    ("islamic-tbla", "ah", Same),
    ("islamic-tbla", "bh", Mirror),
    ("islamic-umalqura", "ah", Same),
    ("islamic-umalqura", "bh", Mirror),
    ("japanese", "ad", Same),
    ("japanese", "ce", Same),
    ("japanese", "bc", Mirror),
    ("japanese", "bce", Mirror),
    ("japanese", "reiwa", Shift(JAPANESE_REIWA_YEAR_OFFSET)),
    ("japanese", "heisei", Shift(JAPANESE_HEISEI_YEAR_OFFSET)),
    ("japanese", "showa", Shift(JAPANESE_SHOWA_YEAR_OFFSET)),
    ("japanese", "taisho", Shift(JAPANESE_TAISHO_YEAR_OFFSET)),
    ("japanese", "meiji", Shift(JAPANESE_MEIJI_YEAR_OFFSET)),
    ("persian", "ap", Same),
    ("roc", "roc", Same),
    ("roc", "broc", Mirror),
];

pub fn calendar_year_from_era(era: &str, year: i32, calendar: &str) -> Option<i32> {
    let era = era.to_ascii_lowercase();
    ERA_YEAR_RULES.iter().find_map(|&(name, candidate, rule)| {
        (name == calendar && candidate == era.as_str()).then(|| rule.apply(year))
    })
}
