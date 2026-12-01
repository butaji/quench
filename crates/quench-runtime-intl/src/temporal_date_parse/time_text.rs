use super::*;

pub(super) fn has_time_junk(text: &str) -> bool {
    let base = text.split('[').next().unwrap_or("");
    base.split_once(['T', 't']).is_some_and(|(_, time)| {
        time.chars()
            .any(|ch| !ch.is_ascii_digit() && !":.,+-Zz".contains(ch))
    })
}

pub(super) fn has_excess_fraction(text: &str) -> bool {
    text.split('[')
        .next()
        .and_then(|base| base.find('.').map(|index| &base[index + 1..]))
        .is_some_and(|digits| {
            digits.bytes().take_while(u8::is_ascii_digit).count() > MAX_FRACTION_DIGITS
        })
}

pub(super) fn has_utc_designator(text: &str) -> bool {
    text.split('[')
        .next()
        .is_some_and(|base| base.ends_with(['Z', 'z']))
}

pub(super) fn has_empty_time_designator(text: &str) -> bool {
    text.split('[')
        .next()
        .is_some_and(|base| base.ends_with(['T', 't']))
}

pub(super) fn has_fractional_minutes(text: &str) -> bool {
    let Some(time) = text
        .split('[')
        .next()
        .unwrap_or(text)
        .split(['T', 't', ' '])
        .nth(1)
        .and_then(|time| time.split('[').next())
    else {
        return false;
    };
    let time = time
        .get(1..)
        .and_then(|tail| tail.find(['+', '-']).map(|index| &time[..index + 1]))
        .unwrap_or(time);
    if !time.contains(':') {
        return time.contains(['.', ','])
            && time
                .split(['.', ','])
                .next()
                .is_some_and(|clock| clock.len() != COMPACT_ISO_TIME_SECONDS_DIGITS);
    }
    let mut fields = time.split(':');
    let hours = fields.next().unwrap_or("");
    let minutes = fields.next().unwrap_or("");
    hours.contains(['.', ',']) || minutes.contains(['.', ','])
}

pub(super) fn has_invalid_time(text: &str) -> bool {
    let Some(time) = text
        .split('[')
        .next()
        .unwrap_or(text)
        .split(['T', 't', ' '])
        .nth(1)
    else {
        return false;
    };
    let time = time.trim_end_matches(['Z', 'z']);
    let clock = time
        .get(1..)
        .and_then(|tail| tail.find(['+', '-']).map(|index| &time[..index + 1]))
        .unwrap_or(time);
    let fields = clock.split(':').collect::<Vec<_>>();
    if fields.len() == 1 {
        return invalid_compact_time(fields[0]);
    }
    invalid_clock_fields(&fields)
}

/// Whether the hour, minute and optional second fields of a clock time are out of range.
fn invalid_clock_fields(fields: &[&str]) -> bool {
    if fields.len() > 1
        && (fields[0].len() != TIME_FIELD_DIGITS || fields[1].len() != TIME_FIELD_DIGITS)
    {
        return true;
    }
    let parse_field = |field: &str| field.parse::<u32>().ok();
    let hour_text = fields[0].split(['.', ',']).next().unwrap_or(fields[0]);
    let Some(hour) = parse_field(hour_text) else {
        return true;
    };
    if hour > MAX_CLOCK_HOUR {
        return true;
    }
    let minute_text = fields[1].split(['.', ',']).next().unwrap_or(fields[1]);
    let Some(minute) = parse_field(minute_text) else {
        return true;
    };
    if minute > MAX_CLOCK_MINUTE {
        return true;
    }
    fields.get(SECOND_FIELD_INDEX).is_some_and(|second| {
        let second = second.split(['.', ',']).next().unwrap_or(second);
        second.len() != TIME_FIELD_DIGITS
            || parse_field(second).is_none_or(|second| second > MAX_LEAP_SECOND)
    })
}

/// A compact clock time: `HH`, `HHMM` or `HHMMSS`, with an optional fraction.
fn invalid_compact_time(value: &str) -> bool {
    let clock = value.split(['.', ',']).next().unwrap_or(value);
    let valid_length = matches!(
        clock.len(),
        TIME_FIELD_DIGITS | COMPACT_TIME_MINUTE_END | COMPACT_TIME_SECOND_END
    );
    if !valid_length || !clock.bytes().all(|byte| byte.is_ascii_digit()) {
        return true;
    }
    let hour = clock[..TIME_FIELD_DIGITS]
        .parse::<u32>()
        .unwrap_or(u32::MAX);
    let minute = clock
        .get(TIME_FIELD_DIGITS..COMPACT_TIME_MINUTE_END)
        .and_then(|field| field.parse::<u32>().ok())
        .unwrap_or(0);
    let second = clock
        .get(COMPACT_TIME_MINUTE_END..COMPACT_TIME_SECOND_END)
        .and_then(|field| field.parse::<u32>().ok())
        .unwrap_or(0);
    hour > MAX_CLOCK_HOUR || minute > MAX_CLOCK_MINUTE || second > MAX_LEAP_SECOND
}
