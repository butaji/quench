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
const ERA_YEAR_RULES: &[(CalendarId, &str, EraYearRule)] = &[
    (CalendarId::Buddhist, "be", Same),
    (CalendarId::Coptic, "am", Same),
    (CalendarId::EthiopicAmeteAlem, "aa", Same),
    (
        CalendarId::Ethiopic,
        "aa",
        Shift(-ETHIOPIC_AMETE_ALEM_YEAR_OFFSET),
    ),
    (CalendarId::Ethiopic, "am", Same),
    (CalendarId::Gregory, "ad", Same),
    (CalendarId::Gregory, "ce", Same),
    (CalendarId::Gregory, "bc", Mirror),
    (CalendarId::Gregory, "bce", Mirror),
    (CalendarId::Hebrew, "am", Same),
    (CalendarId::Indian, "shaka", Same),
    (CalendarId::IslamicCivil, "ah", Same),
    (CalendarId::IslamicCivil, "bh", Mirror),
    (CalendarId::IslamicTabular, "ah", Same),
    (CalendarId::IslamicTabular, "bh", Mirror),
    (CalendarId::IslamicUmmAlQura, "ah", Same),
    (CalendarId::IslamicUmmAlQura, "bh", Mirror),
    (CalendarId::Japanese, "ad", Same),
    (CalendarId::Japanese, "ce", Same),
    (CalendarId::Japanese, "bc", Mirror),
    (CalendarId::Japanese, "bce", Mirror),
    (
        CalendarId::Japanese,
        "reiwa",
        Shift(JAPANESE_REIWA_YEAR_OFFSET),
    ),
    (
        CalendarId::Japanese,
        "heisei",
        Shift(JAPANESE_HEISEI_YEAR_OFFSET),
    ),
    (
        CalendarId::Japanese,
        "showa",
        Shift(JAPANESE_SHOWA_YEAR_OFFSET),
    ),
    (
        CalendarId::Japanese,
        "taisho",
        Shift(JAPANESE_TAISHO_YEAR_OFFSET),
    ),
    (
        CalendarId::Japanese,
        "meiji",
        Shift(JAPANESE_MEIJI_YEAR_OFFSET),
    ),
    (CalendarId::Persian, "ap", Same),
    (CalendarId::Roc, "roc", Same),
    (CalendarId::Roc, "broc", Mirror),
];

pub fn calendar_year_from_era(era: &str, year: i32, calendar: CalendarId) -> Option<i32> {
    let era = era.to_ascii_lowercase();
    ERA_YEAR_RULES.iter().find_map(|&(name, candidate, rule)| {
        (name == calendar && candidate == era.as_str()).then(|| rule.apply(year))
    })
}
