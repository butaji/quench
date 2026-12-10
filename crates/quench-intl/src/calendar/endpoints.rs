use super::*;

type TemporalEndpoint = (&'static str, i32, u32, u32, i32, u32, u32, &'static str);
type TemporalYearMonthEdge = (&'static str, i32, u32, &'static str, u32, bool);

// ICU calendar arithmetic does not cover Temporal's full ISO date range.
// Keep the old core's endpoint facts here so all Temporal consumers share them.

const TEMPORAL_ENDPOINTS: &[TemporalEndpoint] = &[
    ("buddhist", -271_821, 4, 19, -271_278, 4, 19, "M04"),
    ("buddhist", 275_760, 9, 13, 276_303, 9, 13, "M09"),
    ("coptic", -271_821, 4, 19, -272_099, 3, 23, "M03"),
    ("coptic", 275_760, 9, 13, 275_471, 5, 22, "M05"),
    ("ethioaa", -271_821, 4, 19, -266_323, 3, 23, "M03"),
    ("ethioaa", 275_760, 9, 13, 281_247, 5, 22, "M05"),
    ("ethiopic", -271_821, 4, 19, -271_823, 3, 23, "M03"),
    ("ethiopic", 275_760, 9, 13, 275_747, 5, 22, "M05"),
    ("hebrew", -271_821, 4, 19, -268_058, 11, 4, "M11"),
    ("hebrew", 275_760, 9, 13, 279_517, 10, 11, "M09"),
    ("indian", -271_821, 4, 19, -271_899, 1, 29, "M01"),
    ("indian", 275_760, 9, 13, 275_682, 6, 22, "M06"),
    ("islamic-civil", -271_821, 4, 19, -280_804, 3, 21, "M03"),
    ("islamic-civil", 275_760, 9, 13, 283_583, 5, 23, "M05"),
    ("islamic-tbla", -271_821, 4, 19, -280_804, 3, 22, "M03"),
    ("islamic-tbla", 275_760, 9, 13, 283_583, 5, 24, "M05"),
    ("islamic-umalqura", -271_821, 4, 19, -280_804, 3, 21, "M03"),
    ("islamic-umalqura", 275_760, 9, 13, 283_583, 5, 23, "M05"),
    ("japanese", -271_821, 4, 19, -271_821, 4, 19, "M04"),
    ("japanese", 275_760, 9, 13, 275_760, 9, 13, "M09"),
    ("persian", -271_821, 4, 19, -272_442, 1, 9, "M01"),
    ("persian", 275_760, 9, 13, 275_139, 7, 12, "M07"),
    ("roc", -271_821, 4, 19, -273_732, 4, 19, "M04"),
    ("roc", 275_760, 9, 13, 273_849, 9, 13, "M09"),
];

const TEMPORAL_MIN_ISO_DATE: (i32, u32, u32) = (-271_821, 4, 19);
const TEMPORAL_MIN_INSTANT_ISO_DATE: (i32, u32, u32) = (-271_821, 4, 20);
const TEMPORAL_MAX_ISO_MONTH: (i32, u32) = (275_760, 9);

const TEMPORAL_YEAR_MONTH_EDGES: &[TemporalYearMonthEdge] = &[
    ("buddhist", -271_278, 5, "M05", 1, false),
    ("buddhist", 276_303, 9, "M09", 1, true),
    ("coptic", -272_099, 4, "M04", 27, false),
    ("coptic", 275_471, 6, "M06", 22, true),
    ("ethioaa", -266_323, 4, "M04", 27, false),
    ("ethioaa", 281_247, 6, "M06", 22, true),
    ("ethiopic", -271_823, 4, "M04", 27, false),
    ("ethiopic", 275_747, 6, "M06", 22, true),
    ("hebrew", -268_058, 12, "M12", 16, false),
    ("hebrew", 279_517, 10, "M09", 3, true),
    ("indian", -271_899, 2, "M02", 21, false),
    ("indian", 275_682, 7, "M07", 23, true),
    ("islamic-civil", -280_804, 4, "M04", 29, false),
    ("islamic-civil", 283_583, 6, "M06", 21, true),
    ("islamic-tbla", -280_804, 4, "M04", 28, false),
    ("islamic-tbla", 283_583, 6, "M06", 20, true),
    ("islamic-umalqura", -280_804, 4, "M04", 29, false),
    ("islamic-umalqura", 283_583, 6, "M06", 21, true),
    ("japanese", -271_821, 5, "M05", 1, false),
    ("japanese", 275_760, 9, "M09", 1, true),
    ("persian", -272_442, 2, "M02", 12, false),
    ("persian", 275_139, 7, "M07", 2, true),
    ("roc", -273_732, 5, "M05", 1, false),
    ("roc", 273_849, 9, "M09", 1, true),
];

pub(super) fn temporal_year_month_edge_date(
    year: i32,
    month: u32,
    calendar: &str,
) -> Option<(i32, u32, u32)> {
    TEMPORAL_YEAR_MONTH_EDGES
        .iter()
        .find_map(|(name, edge_year, edge_month, _, day, maximum)| {
            (*name == calendar && *edge_year == year && *edge_month == month).then_some(
                if *maximum {
                    (TEMPORAL_MAX_ISO_MONTH.0, TEMPORAL_MAX_ISO_MONTH.1, *day)
                } else {
                    (TEMPORAL_MIN_ISO_DATE.0, TEMPORAL_MIN_ISO_DATE.1, *day)
                },
            )
        })
}

pub(super) fn temporal_year_month_edge_fields(
    iso_year: i32,
    iso_month: u32,
    iso_day: u32,
    calendar: &str,
) -> Option<CalendarDate> {
    TEMPORAL_YEAR_MONTH_EDGES
        .iter()
        .find_map(|(name, year, month, month_code, day, maximum)| {
            let (edge_year, edge_month) = if *maximum {
                TEMPORAL_MAX_ISO_MONTH
            } else {
                (TEMPORAL_MIN_ISO_DATE.0, TEMPORAL_MIN_ISO_DATE.1)
            };
            (*name == calendar && (edge_year, edge_month, *day) == (iso_year, iso_month, iso_day))
                .then(|| {
                    let (era, era_year) = endpoint_era(calendar, *year, iso_year);
                    CalendarDate {
                        year: *year,
                        month: *month,
                        day: FIRST_DAY_OF_MONTH_VALUE,
                        month_code: (*month_code).into(),
                        related_year: None,
                        cyclic_year: None,
                        era,
                        era_year,
                        day_of_year: FIRST_DAY_OF_MONTH_VALUE,
                        days_in_month: FIRST_DAY_OF_MONTH_VALUE,
                        days_in_year: DAYS_PER_COMMON_YEAR,
                        months_in_year: ISO_MONTHS_PER_YEAR,
                        is_leap_year: false,
                    }
                })
        })
}

pub(super) fn temporal_endpoint_fields(
    iso_year: i32,
    iso_month: u32,
    iso_day: u32,
    calendar: &str,
) -> Option<CalendarDate> {
    TEMPORAL_ENDPOINTS
        .iter()
        .find_map(|(name, iy, im, id, year, month, day, month_code)| {
            let lower_boundary_projection = (iso_year, iso_month, iso_day)
                == TEMPORAL_MIN_INSTANT_ISO_DATE
                && (*iy, *im, *id) == TEMPORAL_MIN_ISO_DATE;
            (*name == calendar
                && ((*iy, *im, *id) == (iso_year, iso_month, iso_day) || lower_boundary_projection))
                .then(|| {
                    let (era, era_year) = endpoint_era(calendar, *year, iso_year);
                    let day = if lower_boundary_projection {
                        day.saturating_add(1)
                    } else {
                        *day
                    };
                    CalendarDate {
                        year: *year,
                        month: *month,
                        day,
                        month_code: (*month_code).into(),
                        related_year: None,
                        cyclic_year: None,
                        era,
                        era_year,
                        day_of_year: day,
                        days_in_month: day,
                        days_in_year: DAYS_PER_COMMON_YEAR,
                        months_in_year: ISO_MONTHS_PER_YEAR,
                        is_leap_year: false,
                    }
                })
        })
}

pub(super) fn temporal_endpoint_month(year: i32, code: &str, calendar: &str) -> Option<u32> {
    TEMPORAL_ENDPOINTS
        .iter()
        .find_map(|(name, _, _, _, field_year, month, _, field_code)| {
            (*name == calendar && *field_year == year && *field_code == code).then_some(*month)
        })
}

pub(super) fn endpoint_era(
    calendar: &str,
    year: i32,
    iso_year: i32,
) -> (Option<String>, Option<i32>) {
    match era_at_endpoint(calendar, year, iso_year) {
        Some((era, era_year)) => (Some(era.into()), Some(era_year)),
        None => (None, None),
    }
}

fn era_at_endpoint(calendar: &str, year: i32, iso_year: i32) -> Option<(&'static str, i32)> {
    before_origin_era(calendar, year).or_else(|| {
        if calendar == "japanese" {
            return (iso_year >= JAPANESE_REIWA_START_ISO_YEAR)
                .then_some(("reiwa", year - JAPANESE_REIWA_YEAR_OFFSET));
        }
        origin_era(calendar).map(|era| (era, year))
    })
}

/// Eras that count backward from the calendar's origin, before year one.
fn before_origin_era(calendar: &str, year: i32) -> Option<(&'static str, i32)> {
    if year >= 1 {
        return None;
    }
    Some(match calendar {
        "gregory" | "japanese" => ("bce", 1 - year),
        "ethiopic" => ("aa", year + ETHIOPIC_AMETE_ALEM_YEAR_OFFSET),
        "islamic-civil" | "islamic-tbla" | "islamic-umalqura" => ("bh", 1 - year),
        "roc" => ("broc", 1 - year),
        _ => return None,
    })
}

/// The era name a calendar uses from year one onward, where the era year is the calendar year.
fn origin_era(calendar: &str) -> Option<&'static str> {
    ORIGIN_ERA_NAMES
        .iter()
        .find_map(|(name, era)| (*name == calendar).then_some(*era))
}

const ORIGIN_ERA_NAMES: &[(&str, &str)] = &[
    ("buddhist", "be"),
    ("coptic", "am"),
    ("ethioaa", "aa"),
    ("ethiopic", "am"),
    ("gregory", "ce"),
    ("hebrew", "am"),
    ("indian", "shaka"),
    ("islamic-civil", "ah"),
    ("islamic-tbla", "ah"),
    ("islamic-umalqura", "ah"),
    ("persian", "ap"),
    ("roc", "roc"),
];

pub(super) fn temporal_endpoint_iso(
    year: i32,
    month: u32,
    day: u32,
    calendar: &str,
) -> Option<(i32, u32, u32)> {
    TEMPORAL_ENDPOINTS.iter().find_map(
        |(name, iso_year, iso_month, iso_day, field_year, field_month, field_day, _)| {
            let min_boundary_day =
                (*iso_year, *iso_month, *iso_day) == TEMPORAL_MIN_ISO_DATE && *field_day + 1 == day;
            if *name != calendar || *field_year != year || *field_month != month {
                return None;
            }
            if min_boundary_day {
                Some(TEMPORAL_MIN_INSTANT_ISO_DATE)
            } else if *field_day == day {
                Some((*iso_year, *iso_month, *iso_day))
            } else {
                None
            }
        },
    )
}
