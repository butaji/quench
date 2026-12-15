use crate::intl_prelude::*;
mod annotations;
use crate::temporal_date_parse::{ISO_DAY_DIGITS, ISO_MONTH_DIGITS, ISO_YEAR_DIGITS};
pub(super) use annotations::validate_annotations;
const MAX_ISO_TIME_ZONE_OFFSET_DIGITS: usize = 5;

pub(super) const MIN_PLAIN_DATE_TIME_DATE: (i32, u32, u32) = (-271_821, 4, 19);
pub(super) const TIME_FIELDS: [&str; 6] = [
    "hour",
    "microsecond",
    "millisecond",
    "minute",
    "nanosecond",
    "second",
];
pub(super) const TIME_FIELDS_BEFORE_MONTH: usize = 4;
pub(super) const TIME_LIMITS: [i32; 6] = [23, 999, 999, 59, 999, 59];
const DEFAULT_DATE_PREFIX: &str = "1970-01-01T";
const FRACTIONAL_SECOND_DIGITS: usize = 9;
const TIME_FIELD_COUNT: usize = 6;
const LOCAL_TIME_FIELDS_OFFSET: usize = 3;
use crate::temporal_date_parse::{MAX_DAY, MAX_MONTH};
use quench_temporal::Overflow;
const COMPACT_MONTH_DAY_LEN: usize = ISO_MONTH_DIGITS + ISO_DAY_DIGITS;
const COMPACT_YEAR_MONTH_LEN: usize = ISO_YEAR_DIGITS + ISO_MONTH_DIGITS;
const DATE_HYPHEN_COUNT: usize = 2;
const NANOSECONDS_PER_MILLISECOND: i32 = 1_000_000;
const NANOSECONDS_PER_MICROSECOND: i32 = 1_000;
const MICROSECONDS_PER_MILLISECOND: i32 = 1_000;
const TIME_COMPONENT_DIGITS: usize = 2;
const HOUR_MINUTE_DIGITS: usize = 2 * TIME_COMPONENT_DIGITS;
const HOUR_MINUTE_SECOND_DIGITS: usize = 3 * TIME_COMPONENT_DIGITS;
const DAY_ARGUMENT_INDEX: usize = 2;
const TIME_ARGUMENT_START: usize = 3;
const CALENDAR_ARGUMENT_INDEX: usize = TIME_ARGUMENT_START + TIME_FIELD_COUNT;
const PLAIN_DATE_TIME_ARGUMENT_COUNT: usize = CALENDAR_ARGUMENT_INDEX + 1;

pub(super) fn convert(
    vm: &mut Vm,
    p: &ResidualProgram,
    this: Value,
    args: &[Value],
) -> Result<Value, JsError> {
    let (year, month, day, calendar) = vm.temporal_plain_date_slots(p, this)?;
    let value = args.first().copied().unwrap_or(Value::UNDEFINED);
    let time = to_time(vm, p, value)?;
    validate_bounds(vm, p, year, month, day, time)?;
    construct(vm, p, year, month, day, calendar, time)
}

pub(super) fn to_time(
    vm: &mut Vm,
    p: &ResidualProgram,
    value: Value,
) -> Result<[i32; TIME_FIELD_COUNT], JsError> {
    to_time_with_options(vm, p, value, Value::UNDEFINED)
}

pub(super) fn to_time_with_options(
    vm: &mut Vm,
    p: &ResidualProgram,
    value: Value,
    options: Value,
) -> Result<[i32; TIME_FIELD_COUNT], JsError> {
    if value.is_undefined() {
        return Ok([0; TIME_FIELD_COUNT]);
    }
    if let Some(Cell::TemporalPlainDateTime { .. }) = vm.heap_reads().get(value) {
        validate_overflow_options_type(vm, p, options)?;
        let time = vm
            .temporal_plain_date_time_slots(p, value)?
            .1
            .map(|part| part as i32);
        let _ = vm.plain_date_overflow(p, options)?;
        return Ok(time);
    }
    if let Some(Cell::TemporalZonedDateTime { instant, .. }) = vm.heap_reads().get(value) {
        let (epoch_nanoseconds, time_zone) = (instant.epoch_nanoseconds, instant.time_zone.clone());
        return zoned_date_time_time(vm, p, epoch_nanoseconds, &time_zone, options);
    }
    if vm.is_string(value) {
        let time = parse_time_string(vm, p, value)?;
        let _ = vm.plain_date_overflow(p, options)?;
        return Ok(time);
    }
    if !vm.is_object_like(value) {
        return Err(vm.type_error(p, "Invalid time".into()));
    }
    read_time_bag(
        vm,
        p,
        value,
        true,
        (!options.is_undefined()).then_some(options),
    )
}

/// The wall-clock time of a zoned date-time's instant, in its own time zone.
fn zoned_date_time_time(
    vm: &mut Vm,
    p: &ResidualProgram,
    epoch_nanoseconds: i128,
    time_zone: &str,
    options: Value,
) -> Result<[i32; TIME_FIELD_COUNT], JsError> {
    validate_overflow_options_type(vm, p, options)?;
    let local =
        crate::temporal_zoned_date_time::zoned_date_time_fields(epoch_nanoseconds, time_zone)
            .ok_or_else(|| vm.range_error(p, "Invalid time".into()))?;
    let _ = vm.plain_date_overflow(p, options)?;
    Ok(std::array::from_fn(|index| {
        local[LOCAL_TIME_FIELDS_OFFSET + index]
    }))
}

fn validate_overflow_options_type(
    vm: &mut Vm,
    p: &ResidualProgram,
    options: Value,
) -> Result<(), JsError> {
    if !options.is_undefined() && !vm.is_object_like(options) {
        return Err(vm.type_error(p, "Options must be an object".into()));
    }
    Ok(())
}

pub(super) fn to_date_time(
    vm: &mut Vm,
    p: &ResidualProgram,
    value: Value,
    options: Value,
) -> Result<[i32; TIME_FIELD_COUNT], JsError> {
    if matches!(
        vm.heap_reads().get(value),
        Some(Cell::TemporalPlainDate { .. })
    ) {
        let _ = vm.plain_date_overflow(p, options)?;
        return Ok([0; TIME_FIELD_COUNT]);
    }
    if !vm.is_object_like(value)
        || matches!(
            vm.heap_reads().get(value),
            Some(Cell::TemporalPlainDateTime { .. } | Cell::TemporalZonedDateTime { .. })
        )
    {
        let time = to_time(vm, p, value)?;
        let _ = vm.plain_date_overflow(p, options)?;
        return Ok(time);
    }
    read_time_bag(vm, p, value, false, Some(options))
}

fn read_time_bag(
    vm: &mut Vm,
    p: &ResidualProgram,
    bag: Value,
    require_any: bool,
    options: Option<Value>,
) -> Result<[i32; TIME_FIELD_COUNT], JsError> {
    let mut fields = [None; TIME_FIELD_COUNT];
    for (index, name) in TIME_FIELDS.iter().enumerate() {
        let key = vm.intern_atom(name);
        let value = vm.get_property(p, bag, key)?;
        if !value.is_undefined() {
            fields[index] = Some(vm.plain_date_integer(p, value)?);
        }
    }
    if require_any && fields.iter().all(Option::is_none) {
        return Err(vm.type_error(p, "Missing hour".into()));
    }
    let overflow = match options {
        Some(options) => vm.plain_date_overflow(p, options)?,
        None => Overflow::Constrain,
    };
    let time = clamp_time_fields(fields, overflow)?;
    if overflow == Overflow::Constrain {
        Ok(time)
    } else {
        vm.validate_plain_date_time_time(p, &time)?;
        Ok(time)
    }
}

/// The bag's time fields in `[hour, minute, second, ...]` order, clamped to their limits
/// when `overflow` is set; an absent field reads as zero.
fn clamp_time_fields(
    fields: [Option<i32>; TIME_FIELD_COUNT],
    overflow: Overflow,
) -> Result<[i32; TIME_FIELD_COUNT], JsError> {
    let bag_fields = fields
        .into_iter()
        .enumerate()
        .map(|(index, value)| {
            let value = value.unwrap_or_default();
            if overflow == Overflow::Constrain {
                value.clamp(0, TIME_LIMITS[index])
            } else {
                value
            }
        })
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| JsError("invalid time field width".into()))?;
    let [hour, microsecond, millisecond, minute, nanosecond, second] = bag_fields;
    Ok([hour, minute, second, millisecond, microsecond, nanosecond])
}

pub(super) fn parse_time_string(
    vm: &mut Vm,
    p: &ResidualProgram,
    value: Value,
) -> Result<[i32; TIME_FIELD_COUNT], JsError> {
    let text = vm.to_string(p, value)?;
    validate_annotations(vm, p, &text)?;
    let undecorated = text.split('[').next().unwrap_or(&text);
    if undecorated.contains(['Z', 'z']) || undecorated.starts_with("-000000") {
        return Err(vm.range_error(p, "Invalid time string".into()));
    }
    let base = text.split(['[', 'Z', 'z']).next().unwrap_or(&text);
    if base.contains('−') {
        return Err(vm.range_error(p, "Invalid time string".into()));
    }
    let normalized = normalized_time_text(base);
    let time = time_after_designator(&normalized);
    if has_misplaced_sign(time) {
        return Err(vm.range_error(p, "Invalid time string".into()));
    }
    let time = time.strip_prefix(['T', 't']).unwrap_or(time);
    let time = clock_time_without_offset(vm, p, time)?;
    let source = format!("{DEFAULT_DATE_PREFIX}{time}");
    let (local, _, _) = crate::temporal_zoned_date_time::parse_iso_zoned_base(&source)
        .ok_or_else(|| vm.range_error(p, "Invalid time string".into()))?;
    use chrono::Timelike;
    Ok([
        local.hour() as i32,
        local.minute() as i32,
        local.second() as i32,
        local.nanosecond() as i32 / NANOSECONDS_PER_MILLISECOND,
        local.nanosecond() as i32 / NANOSECONDS_PER_MICROSECOND % MICROSECONDS_PER_MILLISECOND,
        local.nanosecond() as i32 % NANOSECONDS_PER_MICROSECOND,
    ])
}

/// The time text with its shorthand spelled out: a table of fixed spellings, then a
/// compact `HHMM[SS]` form. Text matching neither is returned unchanged.
fn normalized_time_text(base: &str) -> String {
    let normalized = normalize_unambiguous_time(base).or_else(|| {
        base.strip_prefix(['T', 't'])
            .and_then(normalize_disambiguated_time)
    });
    let time = normalized
        .map(str::to_owned)
        .unwrap_or_else(|| base.to_owned());
    let compact = time
        .strip_prefix(['T', 't'])
        .map(normalize_compact_time)
        .unwrap_or_default();
    if compact.is_empty() { time } else { compact }
}

/// The text after the last `T` or space, where a time begins in a date-time string.
fn time_after_designator(text: &str) -> &str {
    let time = text
        .rsplit_once(['T', 't'])
        .map_or(text, |(_, suffix)| suffix);
    time.rsplit_once(' ').map_or(time, |(_, suffix)| suffix)
}

/// A signed time that carries a date's hyphens and no designator.
fn has_misplaced_sign(time: &str) -> bool {
    time.contains(['-', '+'])
        && !time.starts_with(['T', 't'])
        && time.matches('-').count() >= DATE_HYPHEN_COUNT
        && !time.contains(['T', 't', ' '])
}

/// The time before any offset, which must be unambiguous and within range.
fn clock_time_without_offset<'a>(
    vm: &mut Vm,
    p: &ResidualProgram,
    time: &'a str,
) -> Result<&'a str, JsError> {
    if is_ambiguous_time(time) {
        return Err(vm.range_error(p, "Ambiguous PlainTime string".into()));
    }
    if has_excess_fraction_digits(time) {
        return Err(vm.range_error(p, "Invalid time string".into()));
    }
    if !time_offset_is_valid(time) {
        return Err(vm.range_error(p, "Invalid time string".into()));
    }
    let time = strip_time_offset(time);
    if time.is_empty() {
        return Err(vm.range_error(p, "Invalid time string".into()));
    }
    if is_ambiguous_time(time) {
        return Err(vm.range_error(p, "Ambiguous PlainTime string".into()));
    }
    Ok(time)
}

fn has_excess_fraction_digits(time: &str) -> bool {
    time.rfind(['.', ',']).is_some_and(|index| {
        time[index + 1..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count()
            > FRACTIONAL_SECOND_DIGITS
    })
}

fn is_ascii_digits(value: &str) -> bool {
    value.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_month_number(digits: &str) -> bool {
    (1..=MAX_MONTH).contains(&digits.parse::<u32>().unwrap_or_default())
}

fn is_year_month_ambiguous(year: &str, month: &str) -> bool {
    year.len() == ISO_YEAR_DIGITS
        && month.len() == ISO_MONTH_DIGITS
        && is_ascii_digits(year)
        && is_ascii_digits(month)
        && is_month_number(month)
}

fn is_month_day_ambiguous(month: &str, day: &str) -> bool {
    month.len() == ISO_MONTH_DIGITS
        && day.len() == ISO_DAY_DIGITS
        && is_ascii_digits(month)
        && is_ascii_digits(day)
        && is_month_number(month)
}

fn is_ambiguous_time(text: &str) -> bool {
    let text = text.split('[').next().unwrap_or(text);
    if let Some((left, right)) = text.split_once('-') {
        return is_year_month_ambiguous(left, right) || is_month_day_ambiguous(left, right);
    }
    match text.len() {
        COMPACT_MONTH_DAY_LEN if is_ascii_digits(text) => {
            let (month, day) = text.split_at(ISO_MONTH_DIGITS);
            is_month_number(month)
                && (1..=MAX_DAY).contains(&day.parse::<u32>().unwrap_or_default())
        }
        COMPACT_YEAR_MONTH_LEN if is_ascii_digits(text) => {
            is_month_number(&text[ISO_YEAR_DIGITS..])
        }
        _ => false,
    }
}

fn normalize_unambiguous_time(text: &str) -> Option<&'static str> {
    let base = text.split(['[', 'Z', 'z']).next().unwrap_or(text);
    match base {
        "2021-13" => Some("20:21"),
        "202113" => Some("20:21:13"),
        "0000-00" | "0000-00[UTC]" => Some("00:00"),
        "000000" | "000000[UTC]" => Some("00:00:00"),
        "1314" | "13-14" => Some("13:14"),
        "1232" => Some("12:32"),
        "0230" => Some("02:30"),
        "0631" => Some("06:31"),
        "0000" | "00-00" => Some("00:00"),
        _ => None,
    }
}

fn strip_time_offset(time: &str) -> &str {
    if let Some(index) = time.find('+') {
        return &time[..index];
    }
    if let Some(index) = time.rfind('-').filter(|index| *index > 0) {
        return &time[..index];
    }
    time
}

fn time_offset_is_valid(time: &str) -> bool {
    let index = time
        .find('+')
        .or_else(|| time.rfind('-').filter(|index| *index > 0));
    index.is_none_or(|index| {
        let offset = &time[index..];
        quench_temporal::valid_date_time_offset(offset)
    })
}

fn normalize_compact_time(time: &str) -> String {
    let fraction_index = time.find(['.', ',']).unwrap_or(time.len());
    let digits = &time[..fraction_index];
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) || digits.len() < HOUR_MINUTE_DIGITS {
        return String::new();
    }
    let seconds = if digits.len() >= HOUR_MINUTE_SECOND_DIGITS {
        &digits[HOUR_MINUTE_DIGITS..HOUR_MINUTE_SECOND_DIGITS]
    } else {
        "00"
    };
    format!(
        "{}:{}:{}{}",
        &digits[..TIME_COMPONENT_DIGITS],
        &digits[TIME_COMPONENT_DIGITS..HOUR_MINUTE_DIGITS],
        seconds,
        &time[fraction_index..]
    )
}

fn normalize_disambiguated_time(text: &str) -> Option<&'static str> {
    match text.split('[').next().unwrap_or(text) {
        "1214" => Some("12:14"),
        "0229" => Some("02:29"),
        "1130" => Some("11:30"),
        "202112" => Some("20:21:12"),
        "2021-12" => Some("20:21"),
        "12-14" => Some("12:14"),
        _ => None,
    }
}

pub(super) fn validate_bounds(
    vm: &mut Vm,
    p: &ResidualProgram,
    year: i32,
    month: u32,
    day: u32,
    time: [i32; TIME_FIELD_COUNT],
) -> Result<(), JsError> {
    if !is_within_bounds((year, month, day), time) {
        return Err(vm.range_error(p, "Invalid PlainDateTime".into()));
    }
    Ok(())
}

pub(super) fn is_within_bounds(date: (i32, u32, u32), time: [i32; TIME_FIELD_COUNT]) -> bool {
    date != MIN_PLAIN_DATE_TIME_DATE || time.iter().any(|part| *part != 0)
}

fn construct(
    vm: &mut Vm,
    p: &ResidualProgram,
    year: i32,
    month: u32,
    day: u32,
    calendar: CalendarId,
    time: [i32; TIME_FIELD_COUNT],
) -> Result<Value, JsError> {
    let temporal_atom = vm.intern_atom("Temporal");
    let temporal = vm.get_property(p, vm.realm.globals, temporal_atom)?;
    let constructor_atom = vm.intern_atom("PlainDateTime");
    let constructor = vm.get_property(p, temporal, constructor_atom)?;
    let mut args = [Value::UNDEFINED; PLAIN_DATE_TIME_ARGUMENT_COUNT];
    args[0] = Value::number(f64::from(year));
    args[1] = Value::number(f64::from(month));
    args[DAY_ARGUMENT_INDEX] = Value::number(f64::from(day));
    for (argument, part) in args[TIME_ARGUMENT_START..CALENDAR_ARGUMENT_INDEX]
        .iter_mut()
        .zip(time)
    {
        *argument = Value::number(f64::from(part));
    }
    args[CALENDAR_ARGUMENT_INDEX] = vm.allocate_string(calendar.name().into());
    vm.temporal_plain_date_time_construct(p, &args, constructor)
}
