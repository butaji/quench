use super::*;
use crate::temporal_difference_options::DEFAULT_ROUND_MODE;
use crate::option_read::get_option;

#[quench_macros::ext(TemporalZonedDateTimeRoundVm)]
impl Vm {
    fn temporal_zoned_date_time_round(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let ZonedDateTimeRecord {
            epoch_nanoseconds,
            time_zone,
            calendar,
        } = self.zoned_receiver(p, this)?;
        let options = args
            .first()
            .copied()
            .ok_or_else(|| self.type_error(p, "Missing rounding options".into()))?;
        if options.is_null() || self.heap_reads().is_symbol(options) {
            return Err(self.type_error(p, "Invalid rounding options".into()));
        }
        let (smallest_unit, increment, rounding_mode) = self.read_round_options(p, options)?;
        let (unit, quantum) = self.round_quantum(p, epoch_nanoseconds, &smallest_unit, increment)?;
        let rounded = self.round_zoned_epoch(
            p,
            epoch_nanoseconds,
            &time_zone,
            unit,
            quantum,
            rounding_mode,
        )?;
        self.make_intrinsic_zoned_date_time(p, ZonedDateTimeRecord {
            epoch_nanoseconds: rounded,
            time_zone,
            calendar,
        })
    }

    /// The smallestUnit, roundingIncrement, and roundingMode of a rounding options argument: a
    /// string is the smallest unit, an object carries all three.
    fn read_round_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<(String, i128, RoundingMode), JsError> {
        if let Some(value) = self.heap_reads().string(options) {
            return Ok((
                value.to_string(),
                MIN_ROUNDING_INCREMENT,
                DEFAULT_ROUND_MODE,
            ));
        }
        if !self.is_object_like(options) {
            return Err(self.type_error(p, "Invalid rounding options".into()));
        }
        let increment = self.read_round_increment(p, options)?;
        let rounding_mode =
            get_option(self, p, options, "roundingMode")?.unwrap_or(DEFAULT_ROUND_MODE);
        let unit = read_option(self, p, options, "smallestUnit")?;
        if unit.is_undefined() {
            return Err(self.range_error(p, "smallestUnit required".into()));
        }
        Ok((self.to_string(p, unit)?, increment, rounding_mode))
    }

    /// The roundingIncrement of a rounding options object: a positive finite number, truncated.
    fn read_round_increment(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<i128, JsError> {
        let increment_value = read_option(self, p, options, "roundingIncrement")?;
        if increment_value.is_undefined() {
            return Ok(MIN_ROUNDING_INCREMENT);
        }
        let increment = self.to_number(p, increment_value)?;
        if !increment.is_finite() || increment <= 0.0 {
            return Err(self.range_error(p, "Invalid roundingIncrement".into()));
        }
        Ok(increment as i128)
    }

    /// The rounding quantum of a smallest unit and increment, checked against the unit's
    /// largest valid increment and, for a day, against the epoch range.
    fn round_quantum(
        &mut self,
        p: &ResidualProgram,
        epoch: i128,
        smallest_unit: &str,
        increment: i128,
    ) -> Result<(TemporalUnit, i128), JsError> {
        let Some((unit, unit_nanoseconds, increment_limit)) = TemporalUnit::from_spelling(smallest_unit)
            .filter(|unit| *unit >= TemporalUnit::Day)
            .and_then(|unit| Some((unit, unit.nanoseconds()?, unit.increment_limit()?)))
        else {
            return Err(self.range_error(p, "Invalid smallestUnit".into()));
        };
        if !zoned_date_time_increment_is_valid(increment, increment_limit) {
            return Err(self.range_error(p, "Invalid roundingIncrement".into()));
        }
        if unit == TemporalUnit::Day && epoch.unsigned_abs() >= MAX_EPOCH_NANOSECONDS as u128 {
            return Err(self.range_error(p, "Invalid epochNanoseconds".into()));
        }
        let quantum = unit_nanoseconds
            .checked_mul(increment)
            .ok_or_else(|| self.range_error(p, "Invalid roundingIncrement".into()))?;
        Ok((unit, quantum))
    }

    /// The epoch nanoseconds of a ZonedDateTime rounded to a quantum of its smallest unit: a day
    /// rounds on the calendar day, any other unit on the local wall-clock time.
    fn round_zoned_epoch(
        &mut self,
        p: &ResidualProgram,
        epoch: i128,
        time_zone: &str,
        unit: TemporalUnit,
        quantum: i128,
        rounding_mode: RoundingMode,
    ) -> Result<i128, JsError> {
        let rounded = if unit == TemporalUnit::Day {
            round_zoned_date_time_day(epoch, time_zone, rounding_mode)
        } else {
            let offset = timezone_offset_nanoseconds(time_zone, epoch)
                .ok_or_else(|| self.range_error(p, "Invalid time zone".into()))?;
            round_zoned_local_nanoseconds(epoch, offset, quantum, rounding_mode)
        }
        .ok_or_else(|| self.range_error(p, "Invalid epochNanoseconds".into()))?;
        Ok(rounded)
    }
}

pub(super) fn zoned_date_time_rounding_quantum(
    options: &ZonedDateTimeStringOptions,
) -> Option<i128> {
    if let Some(unit) = options.smallest_unit {
        return Some(unit.nanoseconds());
    }
    options
        .fractional_second_digits
        .map(|digits| i128::from(DECIMAL_RADIX).pow((MAX_FRACTION_DIGITS - digits) as u32))
}

/// The nanoseconds of a zoned field array's clock, from its hour down to its nanosecond.
fn day_nanoseconds(fields: [i32; 9]) -> i128 {
    i128::from(fields[ZONED_FIELD_HOUR]) * NANOSECONDS_PER_HOUR
        + i128::from(fields[ZONED_FIELD_MINUTE]) * NANOSECONDS_PER_MINUTE
        + i128::from(fields[ZONED_FIELD_SECOND]) * NANOSECONDS_PER_SECOND
        + i128::from(fields[ZONED_FIELD_MILLISECOND]) * i128::from(NANOSECONDS_PER_MILLISECOND)
        + i128::from(fields[ZONED_FIELD_MICROSECOND]) * i128::from(NANOSECONDS_PER_MICROSECOND)
        + i128::from(fields[ZONED_FIELD_NANOSECOND])
}

pub(super) fn round_zoned_date_time_epoch(
    epoch: i128,
    time_zone: &str,
    options: &ZonedDateTimeStringOptions,
) -> Option<i128> {
    let Some(quantum) = zoned_date_time_rounding_quantum(options) else {
        return Some(epoch);
    };
    let fields = zoned_date_time_fields(epoch, time_zone)?;
    let date = chrono::NaiveDate::from_ymd_opt(
        fields[ZONED_FIELD_YEAR],
        fields[ZONED_FIELD_MONTH] as u32,
        fields[ZONED_FIELD_DAY] as u32,
    )?;
    let nanoseconds = day_nanoseconds(fields);
    let rounded =
        quench_temporal::round_temporal_nanoseconds(nanoseconds, quantum, options.rounding_mode)
            * quantum;
    let date = if rounded >= NANOSECONDS_PER_DAY {
        date.succ_opt()?
    } else {
        date
    };
    let nanoseconds = rounded % NANOSECONDS_PER_DAY;
    let hour = nanoseconds / NANOSECONDS_PER_HOUR;
    let minute = nanoseconds / NANOSECONDS_PER_MINUTE % i128::from(SECONDS_PER_MINUTE);
    let second = nanoseconds / NANOSECONDS_PER_SECOND % i128::from(SECONDS_PER_MINUTE);
    let subsecond = nanoseconds % NANOSECONDS_PER_SECOND;
    let local = date.and_hms_nano_opt(
        u32::try_from(hour).ok()?,
        u32::try_from(minute).ok()?,
        u32::try_from(second).ok()?,
        u32::try_from(subsecond).ok()?,
    )?;
    zoned_local_epoch(local, time_zone)
}

pub(super) fn round_zoned_local_nanoseconds(
    epoch_nanoseconds: i128,
    offset_nanoseconds: i128,
    quantum: i128,
    rounding_mode: RoundingMode,
) -> Option<i128> {
    let local_nanoseconds = epoch_nanoseconds.checked_add(offset_nanoseconds)?;
    let quotient = local_nanoseconds.div_euclid(quantum);
    let remainder = local_nanoseconds.rem_euclid(quantum);
    let round_up = rounds_up(
        rounding_mode,
        local_nanoseconds,
        quantum,
        quotient,
        remainder,
    );
    quotient
        .checked_add(i128::from(round_up))?
        .checked_mul(quantum)?
        .checked_sub(offset_nanoseconds)
}

/// Whether a local nanosecond count with the given quotient and remainder rounds up to the next
/// multiple of the quantum under a rounding mode.
fn rounds_up(
    rounding_mode: RoundingMode,
    local_nanoseconds: i128,
    quantum: i128,
    quotient: i128,
    remainder: i128,
) -> bool {
    let tie = remainder * ROUNDING_TIE_FACTOR == quantum;
    let above_tie = remainder * ROUNDING_TIE_FACTOR > quantum;
    match rounding_mode {
        RoundingMode::Trunc | RoundingMode::Floor => false,
        RoundingMode::Ceil | RoundingMode::Expand => remainder != 0,
        RoundingMode::HalfExpand | RoundingMode::HalfCeil => remainder * ROUNDING_TIE_FACTOR >= quantum,
        RoundingMode::HalfFloor => above_tie,
        RoundingMode::HalfTrunc => above_tie || tie && local_nanoseconds < 0,
        RoundingMode::HalfEven => above_tie || tie && quotient % ROUNDING_TIE_FACTOR != 0,
    }
}

pub(super) fn round_zoned_date_time_day(
    epoch_nanoseconds: i128,
    time_zone: &str,
    rounding_mode: RoundingMode,
) -> Option<i128> {
    let (start, next) = zoned_date_time_day_bounds(epoch_nanoseconds, time_zone)?;
    let day_length = next.checked_sub(start)?.max(NANOSECOND);
    let elapsed = epoch_nanoseconds.saturating_sub(start).clamp(0, day_length);
    let elapsed_twice = elapsed.checked_mul(ROUNDING_TIE_FACTOR)?;
    let round_up = match rounding_mode {
        RoundingMode::Trunc | RoundingMode::Floor => false,
        RoundingMode::Ceil | RoundingMode::Expand => elapsed != 0,
        RoundingMode::HalfExpand | RoundingMode::HalfCeil => elapsed_twice >= day_length,
        RoundingMode::HalfFloor | RoundingMode::HalfTrunc | RoundingMode::HalfEven => {
            elapsed_twice > day_length
        }
    };
    Some(if round_up { next } else { start })
}

fn zoned_date_time_increment_is_valid(increment: i128, limit: i128) -> bool {
    increment >= MIN_ROUNDING_INCREMENT
        && if limit == MIN_ROUNDING_INCREMENT {
            increment == MIN_ROUNDING_INCREMENT
        } else {
            increment < limit && limit % increment == 0
        }
}
