use super::*;

pub(super) fn is_plain_month_day_native(native: Native) -> bool {
    matches!(
        native,
        Native::TemporalPlainMonthDayCalendarIdGetter
            | Native::TemporalPlainMonthDayDayGetter
            | Native::TemporalPlainMonthDayMonthCodeGetter
            | Native::TemporalPlainMonthDayEquals
            | Native::TemporalPlainMonthDayToPlainDate
            | Native::TemporalPlainMonthDayWith
            | Native::TemporalPlainMonthDayValueOf
    )
}

pub(super) fn is_plain_year_month_native(native: Native) -> bool {
    matches!(
        native,
        Native::TemporalPlainYearMonthCalendarIdGetter
            | Native::TemporalPlainYearMonthYearGetter
            | Native::TemporalPlainYearMonthMonthGetter
            | Native::TemporalPlainYearMonthMonthCodeGetter
            | Native::TemporalPlainYearMonthEraGetter
            | Native::TemporalPlainYearMonthEraYearGetter
            | Native::TemporalPlainYearMonthReferenceISODayGetter
            | Native::TemporalPlainYearMonthDaysInMonthGetter
            | Native::TemporalPlainYearMonthDaysInYearGetter
            | Native::TemporalPlainYearMonthMonthsInYearGetter
            | Native::TemporalPlainYearMonthInLeapYearGetter
            | Native::TemporalPlainYearMonthEquals
            | Native::TemporalPlainYearMonthAdd
            | Native::TemporalPlainYearMonthSubtract
            | Native::TemporalPlainYearMonthUntil
            | Native::TemporalPlainYearMonthSince
            | Native::TemporalPlainYearMonthWith
            | Native::TemporalPlainYearMonthValueOf
            | Native::TemporalPlainYearMonthToPlainDate
    )
}

pub(super) fn parse_plain_month_day_string(
    vm: &mut Vm,
    p: &ResidualProgram,
    text: &str,
) -> Result<(crate::temporal_date::IsoDate, CalendarId), JsError> {
    if text.contains(['\u{2212}', 'Z', 'z']) || text.starts_with("-000000") {
        return Err(vm.range_error(p, "Invalid PlainMonthDay".into()));
    }
    if let Some(date) = temporal_date_parse::parse_plain_month_day_string(text) {
        return Ok(date);
    }
    let (local, _, _) = crate::temporal_zoned_date_time::parse_iso_zoned_base(text)
        .ok_or_else(|| vm.range_error(p, "Invalid PlainMonthDay".into()))?;
    use chrono::Datelike;
    let date = checked_iso_date(local.year(), local.month() as i32, local.day() as i32)
        .ok_or_else(|| vm.range_error(p, "Invalid PlainMonthDay".into()))?;
    let calendar = temporal_date_parse::parse_calendar_identifier(text)
        .ok_or_else(|| vm.range_error(p, "Invalid calendar".into()))?;
    Ok((date, calendar))
}

pub(super) fn parse_plain_year_month_string(
    vm: &mut Vm,
    p: &ResidualProgram,
    text: &str,
) -> Result<(crate::temporal_date::IsoDate, CalendarId), JsError> {
    if let Some(date) = temporal_date_parse::parse_plain_date_string(text) {
        validate_plain_year_month_calendar_string(vm, p, text, date.1)?;
        return Ok(date);
    }
    if let Some((padded, year, month)) = normalize_year_month_date(text) {
        if let Some(date) = temporal_date_parse::parse_plain_date_string(&padded) {
            validate_plain_year_month_calendar_string(vm, p, text, date.1)?;
            return Ok(date);
        }
        if !text.contains(['Z', 'z'])
            && let Some((local, _, _)) = crate::temporal_zoned_date_time::parse_iso_zoned_base(text)
        {
            use chrono::Datelike;
            let date = checked_iso_date(local.year(), local.month() as i32, 1)
                .ok_or_else(|| vm.range_error(p, "Invalid PlainYearMonth".into()))?;
            let calendar = temporal_date_parse::parse_calendar_identifier(text)
                .ok_or_else(|| vm.range_error(p, "Invalid PlainYearMonth".into()))?;
            validate_plain_year_month_calendar_string(vm, p, text, calendar)?;
            return Ok((date, calendar));
        }
        if !text.contains(['Z', 'z'])
            && let Ok(parsed) = parse_plain_year_month_boundary(vm, p, text, year, month)
        {
            validate_plain_year_month_calendar_string(vm, p, text, parsed.1)?;
            return Ok(parsed);
        }
    }
    Err(vm.range_error(p, "Invalid PlainYearMonth".into()))
}

pub(super) fn validate_plain_year_month_calendar_string(
    vm: &mut Vm,
    p: &ResidualProgram,
    text: &str,
    calendar: CalendarId,
) -> Result<(), JsError> {
    let base = text.split('[').next().unwrap_or(text);
    if calendar != CalendarId::Iso8601
        && !base.contains(['T', 't', ' '])
        && base.len() <= BARE_YEAR_MONTH_LENGTH
    {
        return Err(vm.range_error(p, "Invalid PlainYearMonth".into()));
    }
    Ok(())
}

pub(super) fn normalize_year_month_date(text: &str) -> Option<(String, i32, u32)> {
    let annotation = text.find('[').unwrap_or(text.len());
    let (base, suffix) = text.split_at(annotation);
    let time_start = base.find(['T', 't', ' ']).unwrap_or(base.len());
    let (date, time) = base.split_at(time_start);
    let (year, month) = year_month_components(date)?;
    let time = normalize_iso_time(time)?;
    Some((
        format!("{year}-{month}-01{time}{suffix}"),
        year.parse().ok()?,
        month.parse().ok()?,
    ))
}

pub(super) fn normalize_iso_time(time: &str) -> Option<String> {
    if time.is_empty() {
        return Some(String::new());
    }
    let (designator, clock_and_offset) = time.split_at(1);
    let offset_start = clock_and_offset
        .find(['+', '-'])
        .map(|index| index + 1)
        .unwrap_or(time.len());
    let (clock, offset) = time[1..].split_at(offset_start - 1);
    let fraction_start = clock.find(['.', ',']).unwrap_or(clock.len());
    let (clock, fraction) = clock.split_at(fraction_start);
    let clock = match clock.len() {
        BASIC_ISO_TIME_MINUTES_LENGTH => {
            format!("{}:{}", &clock[..2], &clock[2..])
        }
        BASIC_ISO_TIME_SECONDS_LENGTH => {
            format!("{}:{}:{}", &clock[..2], &clock[2..4], &clock[4..])
        }
        _ => clock.to_owned(),
    };
    let offset = normalize_iso_offset(offset)?;
    Some(format!("{designator}{clock}{fraction}{offset}"))
}

pub(super) fn normalize_iso_offset(offset: &str) -> Option<String> {
    if offset.is_empty() {
        return Some(String::new());
    }
    let (sign, digits) = offset.split_at(1);
    match digits.len() {
        BASIC_ISO_TIME_MINUTES_LENGTH if digits.bytes().all(|byte| byte.is_ascii_digit()) => {
            Some(format!("{sign}{}:{}", &digits[..2], &digits[2..]))
        }
        BASIC_ISO_TIME_SECONDS_LENGTH if digits.bytes().all(|byte| byte.is_ascii_digit()) => Some(
            format!("{sign}{}:{}:{}", &digits[..2], &digits[2..4], &digits[4..]),
        ),
        _ => Some(offset.to_owned()),
    }
}

pub(super) fn year_month_components(date: &str) -> Option<(&str, &str)> {
    if date.bytes().all(|byte| byte.is_ascii_digit()) {
        return compact_year_month_components(date, BASIC_ISO_YEAR_LENGTH);
    }
    if date.starts_with(['+', '-']) && date[1..].bytes().all(|byte| byte.is_ascii_digit()) {
        return compact_year_month_components(date, EXTENDED_ISO_YEAR_LENGTH);
    }
    let fields = date.split('-').collect::<Vec<_>>();
    match fields.as_slice() {
        ["", year, month] if valid_iso_month(month) => Some((&date[..year.len() + 1], *month)),
        ["", year, month, day] if valid_iso_month(month) && valid_iso_day(day) => {
            Some((&date[..year.len() + 1], *month))
        }
        [year, month] if valid_iso_month(month) => Some((*year, *month)),
        [year, month, day] if valid_iso_month(month) && valid_iso_day(day) => Some((*year, *month)),
        _ => None,
    }
}

pub(super) fn valid_iso_month(value: &str) -> bool {
    value.len() == ISO_MONTH_CODE_DIGITS && value.bytes().all(|byte| byte.is_ascii_digit())
}

pub(super) fn valid_iso_day(value: &str) -> bool {
    valid_iso_month(value)
}

/// The year and month of a compact `YYYYMM[DD]` or `±YYYYYYMM[DD]` date whose year is `year_length`
/// characters: the month is the two digits after the year, and an optional day follows.
pub(super) fn compact_year_month_components(
    date: &str,
    year_length: usize,
) -> Option<(&str, &str)> {
    let month_end = year_length + ISO_MONTH_CODE_DIGITS;
    (date.len() == month_end || date.len() == month_end + ISO_MONTH_CODE_DIGITS)
        .then(|| (&date[..year_length], &date[year_length..month_end]))
}

pub(super) fn parse_plain_year_month_boundary(
    vm: &mut Vm,
    p: &ResidualProgram,
    text: &str,
    year: i32,
    month: u32,
) -> Result<(crate::temporal_date::IsoDate, CalendarId), JsError> {
    let lower_edge =
        year == crate::temporal_date::MIN_ISO_YEAR && month as i32 == MIN_SUPPORTED_ISO_MONTH;
    let upper_edge =
        year == crate::temporal_date::MAX_ISO_YEAR && month as i32 == MAX_SUPPORTED_ISO_MONTH;
    if !lower_edge && !upper_edge {
        return Err(vm.range_error(p, "Invalid PlainYearMonth".into()));
    }
    let calendar = if !text.contains('[') {
        CalendarId::Iso8601
    } else {
        temporal_date_parse::parse_calendar_identifier(text)
            .ok_or_else(|| vm.range_error(p, "Invalid PlainYearMonth".into()))?
    };
    Ok((
        crate::temporal_date::IsoDate {
            year,
            month,
            day: DEFAULT_REFERENCE_ISO_DAY,
        },
        calendar,
    ))
}
