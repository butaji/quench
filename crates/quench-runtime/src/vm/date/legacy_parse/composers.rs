//! The legacy date composers: each gathers one kind of numeral and writes its validated components.
use super::super::{
    DATE_COMPONENT_COUNT, DAY_COMPONENT, HOUR_COMPONENT, MILLISECOND_COMPONENT, MINUTE_COMPONENT,
    MONTH_COMPONENT, SECOND_COMPONENT, YEAR_COMPONENT,
};
use super::*;

/// The slot of each time field in `TimeComposer::components`, which is also how many fields precede it.
const HOUR_SLOT: usize = 0;
const MINUTE_SLOT: usize = 1;
const SECOND_SLOT: usize = 2;
const MILLISECOND_SLOT: usize = 3;

#[derive(Default)]
pub(super) struct DayComposer {
    components: Vec<i64>,
    pub(super) named_month: Option<i64>,
}

impl DayComposer {
    pub(super) fn add(&mut self, value: i64) -> bool {
        let fits = self.components.len() < DAY_COMPONENT_COUNT;
        if fits {
            self.components.push(value);
        }
        fits
    }

    pub(super) fn write(mut self, output: &mut [f64; DATE_COMPONENT_COUNT]) -> bool {
        if self.components.is_empty() {
            return false;
        }
        self.components
            .resize(DAY_COMPONENT_COUNT, DEFAULT_DAY_COMPONENT);
        let [first, second, third] = [
            self.components[0],
            self.components[1],
            self.components[DAY_COMPONENT_COUNT - 1],
        ];
        let (year, month, day) = match self.named_month {
            None if !is_day(first) => (first, second, third),
            None => (third, first, second),
            Some(month) if !is_day(first) => (first, month, second),
            Some(month) => (second, month, first),
        };
        let year = match year {
            0..=TWO_DIGIT_YEAR_PIVOT => year + TWENTY_FIRST_CENTURY,
            ..=TWO_DIGIT_YEAR_MAX => year + TWENTIETH_CENTURY,
            _ => year,
        };
        if !(1..=MAX_MONTH).contains(&month) || !is_day(day) {
            return false;
        }
        output[YEAR_COMPONENT] = year as f64;
        output[MONTH_COMPONENT] = (month - 1) as f64;
        output[DAY_COMPONENT] = day as f64;
        true
    }
}

fn is_day(value: i64) -> bool {
    (1..=MAX_DAY).contains(&value)
}

fn is_minute(value: i64) -> bool {
    (0..=MAX_MINUTE).contains(&value)
}

#[derive(Default)]
pub(super) struct TimeComposer {
    components: Vec<i64>,
    pub(super) hour_offset: Option<i64>,
}

impl TimeComposer {
    pub(super) fn is_empty(&self) -> bool {
        self.components.is_empty()
    }

    pub(super) fn is_expecting(&self, value: i64) -> bool {
        match self.components.len() {
            MINUTE_SLOT => is_minute(value),
            SECOND_SLOT => (0..=MAX_SECOND).contains(&value),
            MILLISECOND_SLOT => (0..=MAX_MILLISECOND).contains(&value),
            _ => false,
        }
    }

    pub(super) fn add(&mut self, value: i64) -> bool {
        let fits = self.components.len() < TIME_COMPONENT_COUNT;
        if fits {
            self.components.push(value);
        }
        fits
    }

    pub(super) fn add_final(&mut self, value: i64) -> bool {
        let added = self.add(value);
        if added {
            self.components.resize(TIME_COMPONENT_COUNT, 0);
        }
        added
    }

    pub(super) fn write(mut self, output: &mut [f64; DATE_COMPONENT_COUNT]) -> bool {
        self.components.resize(TIME_COMPONENT_COUNT, 0);
        let [mut hour, minute, second, millisecond] = [
            self.components[HOUR_SLOT],
            self.components[MINUTE_SLOT],
            self.components[SECOND_SLOT],
            self.components[MILLISECOND_SLOT],
        ];
        if let Some(offset) = self.hour_offset {
            if !(0..=MAX_HOUR_12).contains(&hour) {
                return false;
            }
            hour = hour % HOURS_PER_HALF_DAY + offset;
        }
        let in_range = (0..=MAX_HOUR).contains(&hour)
            && is_minute(minute)
            && (0..=MAX_SECOND).contains(&second)
            && (0..=MAX_MILLISECOND).contains(&millisecond);
        if !in_range && (hour, minute, second, millisecond) != (END_OF_DAY_HOUR, 0, 0, 0) {
            return false;
        }
        output[HOUR_COMPONENT] = hour as f64;
        output[MINUTE_COMPONENT] = minute as f64;
        output[SECOND_COMPONENT] = second as f64;
        output[MILLISECOND_COMPONENT] = millisecond as f64;
        true
    }
}

#[derive(Default)]
pub(super) struct ZoneComposer {
    pub(super) sign: Option<i64>,
    pub(super) hour: Option<i64>,
    pub(super) minute: Option<i64>,
}

impl ZoneComposer {
    pub(super) fn set_hours(&mut self, offset_hours: i64) {
        self.sign = Some(if offset_hours < 0 { -1 } else { 1 });
        self.hour = Some(offset_hours.abs());
        self.minute = Some(0);
    }

    pub(super) fn is_expecting(&self, value: i64) -> bool {
        self.hour.is_some() && self.minute.is_none() && is_minute(value)
    }

    pub(super) fn is_utc(&self) -> bool {
        self.hour == Some(0) && self.minute == Some(0)
    }

    /// The UTC offset in milliseconds, or `None` for local time.
    pub(super) fn write(self) -> Option<Option<i64>> {
        let Some(sign) = self.sign else {
            return Some(None);
        };
        let seconds = self.hour.unwrap_or(0) * SECONDS_PER_HOUR
            + self.minute.unwrap_or(0) * SECONDS_PER_MINUTE;
        (seconds <= MAX_ZONE_OFFSET_SECONDS)
            .then_some(Some(sign * seconds * MILLISECONDS_PER_SECOND))
    }
}
