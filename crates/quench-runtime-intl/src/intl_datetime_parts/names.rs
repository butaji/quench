use super::*;
use quench_intl::CalendarId;

const HEBREW_MONTHS_EN: &[(&str, &str)] = &[
    ("M01", "Tishri"),
    ("M02", "Heshvan"),
    ("M03", "Kislev"),
    ("M04", "Tevet"),
    ("M05", "Shevat"),
    ("M05L", "Adar I"),
    ("M06", "Adar"),
    ("M07", "Nisan"),
    ("M08", "Iyar"),
    ("M09", "Sivan"),
    ("M10", "Tamuz"),
    ("M11", "Av"),
    ("M12", "Elul"),
];
const ISLAMIC_MONTHS_EN: &[&str] = &[
    "Muharram",
    "Safar",
    "Rabiʻ I",
    "Rabiʻ II",
    "Jumada I",
    "Jumada II",
    "Rajab",
    "Shaʻban",
    "Ramadan",
    "Shawwal",
    "Dhuʻl-Qiʻdah",
    "Dhuʻl-Hijjah",
];

pub(super) fn localized_calendar_month_name(
    fields: &DateTimeFields,
    style: &str,
    locale: Option<&str>,
) -> Option<String> {
    if !locale.is_some_and(|locale| locale.starts_with("en")) {
        return None;
    }
    let name = match fields.calendar? {
        CalendarId::Hebrew => {
            let code = fields.month_code.as_deref()?;
            HEBREW_MONTHS_EN
                .iter()
                .find_map(|(month_code, name)| (*month_code == code).then_some(*name))?
        }
        CalendarId::IslamicCivil | CalendarId::IslamicTabular | CalendarId::IslamicUmmAlQura => {
            ISLAMIC_MONTHS_EN.get(fields.month.checked_sub(FIRST_MONTH_NUMBER)? as usize)?
        }
        CalendarId::Buddhist
        | CalendarId::Chinese
        | CalendarId::Coptic
        | CalendarId::Dangi
        | CalendarId::EthiopicAmeteAlem
        | CalendarId::Ethiopic
        | CalendarId::Gregory
        | CalendarId::Indian
        | CalendarId::Iso8601
        | CalendarId::Japanese
        | CalendarId::Persian
        | CalendarId::Roc => return None,
    };
    Some(match style {
        "long" => name.to_string(),
        "numeric" | "2-digit" if fields.calendar == Some(CalendarId::Hebrew) => name.to_string(),
        "short" => name.chars().take(SHORT_MONTH_LENGTH).collect(),
        "narrow" => name.chars().next()?.to_string(),
        _ => return None,
    })
}

pub(super) fn era_code_value(code: &str, style: &str) -> String {
    let (long, short) = match code {
        "ce" => ("Anno Domini", "AD"),
        "bce" => ("Before Christ", "BC"),
        "be" => ("Buddhist Era", "BE"),
        "ah" => ("Anno Hegirae", "AH"),
        "am" => ("Anno Mundi", "AM"),
        other => (other, other),
    };
    match style {
        "long" => long.to_string(),
        "narrow" => short.chars().next().unwrap_or_default().to_string(),
        _ => short.to_string(),
    }
}

pub(super) fn cyclic_year_name(year: u8, locale: Option<&str>) -> String {
    if locale.is_some_and(|locale| locale.starts_with("zh")) {
        const STEMS: [&str; CYCLIC_STEM_COUNT] =
            ["甲", "乙", "丙", "丁", "戊", "己", "庚", "辛", "壬", "癸"];
        const BRANCHES: [&str; CYCLIC_BRANCH_COUNT] = [
            "子", "丑", "寅", "卯", "辰", "巳", "午", "未", "申", "酉", "戌", "亥",
        ];
        let index = usize::from(year.saturating_sub(1));
        format!(
            "{}{}",
            STEMS[index % STEMS.len()],
            BRANCHES[index % BRANCHES.len()]
        )
    } else {
        "1".into()
    }
}

pub(super) fn day_period_value(hour: u32, style: &str) -> &'static str {
    let (long, short, narrow) = match hour {
        0..=NIGHT_END_HOUR | LATE_NIGHT_START_HOUR..=HOURS_PER_DAY => {
            ("at night", "at night", "at night")
        }
        MORNING_START_HOUR..=MORNING_END_HOUR => {
            ("in the morning", "in the morning", "in the morning")
        }
        NOON_HOUR => (PERIOD_NOON, PERIOD_NOON, PERIOD_NARROW_NOON),
        EVENING_START_HOUR..=EVENING_END_HOUR => {
            ("in the evening", "in the evening", "in the evening")
        }
        _ => ("in the afternoon", "in the afternoon", "in the afternoon"),
    };
    match style {
        "narrow" => narrow,
        "short" => short,
        _ => long,
    }
}

pub(super) fn format_weekday(fields: &DateTimeFields, style: &str) -> String {
    const WEEKDAYS: [&str; DAYS_PER_WEEK] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    let weekday = fields.weekday;
    let index = (weekday % DAYS_PER_WEEK_U32) as usize;
    let name = WEEKDAYS[index];
    match style {
        "short" => name[..SHORT_WEEKDAY_LENGTH].to_string(),
        "narrow" => name[..FIRST_WEEKDAY_CHAR].to_string(),
        _ => name.to_string(),
    }
}

const MONTH_NAMES: [&str; MONTHS_PER_YEAR] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MONTH_ABBREVIATIONS: [&str; MONTHS_PER_YEAR] = quench_runtime::units::MONTH_ABBREVIATIONS;

fn display_month(fields: &DateTimeFields) -> u32 {
    if !matches!(
        fields.calendar,
        Some(CalendarId::Chinese | CalendarId::Dangi)
    ) {
        return fields.month;
    }
    fields
        .month_code
        .as_deref()
        .and_then(|code| code.strip_prefix(MONTH_CODE_PREFIX))
        .and_then(|digits| {
            digits
                .trim_end_matches(LEAP_MONTH_CODE_SUFFIX)
                .parse::<u32>()
                .ok()
        })
        .unwrap_or(fields.month)
}

pub(super) fn month_value(fields: &DateTimeFields, style: &str, locale: Option<&str>) -> String {
    let display_month = display_month(fields);
    let month_index = display_month.saturating_sub(FIRST_MONTH_NUMBER) as usize;
    let month = match style {
        "long" => MONTH_NAMES.get(month_index).copied(),
        "short" => MONTH_ABBREVIATIONS.get(month_index).copied(),
        "narrow" => MONTH_NAMES
            .get(month_index)
            .map(|name| &name[..FIRST_WEEKDAY_CHAR]),
        "2-digit" => Some(if display_month < DECIMAL_RADIX {
            "0"
        } else {
            ""
        }),
        _ => None,
    };
    localized_calendar_month_name(fields, style, locale).unwrap_or_else(|| match (style, month) {
        ("long" | "short" | "narrow", Some(name)) => name.to_string(),
        ("2-digit", Some(prefix)) => format!("{prefix}{display_month}"),
        _ => display_month.to_string(),
    })
}
