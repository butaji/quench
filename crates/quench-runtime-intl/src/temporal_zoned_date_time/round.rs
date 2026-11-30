use super::*;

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
        let (smallest_unit, increment, rounding_mode) =
            if let Some(value) = self.heap_reads().string(options) {
                (
                    value.to_string(),
                    MIN_ROUNDING_INCREMENT,
                    "halfExpand".to_owned(),
                )
            } else {
                if !self.is_object_like(options) {
                    return Err(self.type_error(p, "Invalid rounding options".into()));
                }
                let increment_value = self.get_option_property(p, options, "roundingIncrement")?;
                let increment = if increment_value.is_undefined() {
                    MIN_ROUNDING_INCREMENT
                } else {
                    let increment = self.to_number(p, increment_value)?;
                    if !increment.is_finite() || increment <= 0.0 {
                        return Err(self.range_error(p, "Invalid roundingIncrement".into()));
                    }
                    increment as i128
                };
                let mode_value = self.get_option_property(p, options, "roundingMode")?;
                let rounding_mode = if mode_value.is_undefined() {
                    "halfExpand".to_owned()
                } else {
                    self.to_string(p, mode_value)?
                };
                let unit = self.get_option_property(p, options, "smallestUnit")?;
                if unit.is_undefined() {
                    return Err(self.range_error(p, "smallestUnit required".into()));
                }
                (
                    self.to_string(p, unit)?,
                    increment,
                    rounding_mode,
                )
            };
        let smallest_unit = smallest_unit.strip_suffix('s').unwrap_or(&smallest_unit);
        let Some((_, unit_nanoseconds, increment_limit)) = ZONED_DATE_TIME_ROUND_UNITS
            .iter()
            .find(|(unit, _, _)| *unit == smallest_unit)
        else {
            return Err(self.range_error(p, "Invalid smallestUnit".into()));
        };
        if !zoned_date_time_increment_is_valid(increment, *increment_limit) {
            return Err(self.range_error(p, "Invalid roundingIncrement".into()));
        }
        if smallest_unit == "day"
            && epoch_nanoseconds.unsigned_abs() >= MAX_EPOCH_NANOSECONDS as u128
        {
            return Err(self.range_error(p, "Invalid epochNanoseconds".into()));
        }
        let quantum = unit_nanoseconds
            .checked_mul(increment)
            .ok_or_else(|| self.range_error(p, "Invalid roundingIncrement".into()))?;
        let rounded = if smallest_unit == "day" {
            round_zoned_date_time_day(epoch_nanoseconds, &time_zone, &rounding_mode)
        } else {
            let offset = timezone_offset_nanoseconds(&time_zone, epoch_nanoseconds)
                .ok_or_else(|| self.range_error(p, "Invalid time zone".into()))?;
            round_zoned_local_nanoseconds(epoch_nanoseconds, offset, quantum, &rounding_mode)
        }
        .ok_or_else(|| self.range_error(p, "Invalid epochNanoseconds".into()))?;
        let constructor = self.temporal_zoned_date_time_intrinsic_constructor(p)?;
        self.make_temporal_zoned_date_time(
            p,
            constructor,
            ZonedDateTimeRecord {
                epoch_nanoseconds: rounded,
                time_zone,
                calendar,
            },
        )
    }
}

pub(super) fn zoned_date_time_rounding_quantum(options: &ZonedDateTimeStringOptions) -> Option<i128> {
    if let Some(unit) = options.smallest_unit.as_deref() {
        return match unit {
            "hour" => Some(NANOSECONDS_PER_HOUR),
            "minute" => Some(NANOSECONDS_PER_MINUTE),
            "second" => Some(NANOSECONDS_PER_SECOND),
            "millisecond" => Some(NANOSECONDS_PER_MILLISECOND as i128),
            "microsecond" => Some(NANOSECONDS_PER_MICROSECOND as i128),
            "nanosecond" => Some(1),
            _ => None,
        };
    }
    options
        .fractional_second_digits
        .map(|digits| i128::from(DECIMAL_RADIX).pow((MAX_FRACTION_DIGITS - digits) as u32))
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
    let date = chrono::NaiveDate::from_ymd_opt(fields[ZONED_FIELD_YEAR], fields[ZONED_FIELD_MONTH] as u32, fields[ZONED_FIELD_DAY] as u32)?;
    let nanoseconds = i128::from(fields[ZONED_FIELD_HOUR]) * NANOSECONDS_PER_HOUR
        + i128::from(fields[ZONED_FIELD_MINUTE]) * NANOSECONDS_PER_MINUTE
        + i128::from(fields[ZONED_FIELD_SECOND]) * NANOSECONDS_PER_SECOND
        + i128::from(fields[ZONED_FIELD_MILLISECOND]) * i128::from(NANOSECONDS_PER_MILLISECOND)
        + i128::from(fields[ZONED_FIELD_MICROSECOND]) * i128::from(NANOSECONDS_PER_MICROSECOND)
        + i128::from(fields[ZONED_FIELD_NANOSECOND]);
    let rounded =
        quench_temporal::round_temporal_nanoseconds(nanoseconds, quantum, &options.rounding_mode)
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

pub(super) fn normalize_smallest_unit(unit: &str) -> &str {
    unit.strip_suffix('s')
        .filter(|singular| SMALLEST_UNITS.contains(singular))
        .unwrap_or(unit)
}

pub(super) fn round_zoned_local_nanoseconds(
    epoch_nanoseconds: i128,
    offset_nanoseconds: i128,
    quantum: i128,
    rounding_mode: &str,
) -> Option<i128> {
    let local_nanoseconds = epoch_nanoseconds.checked_add(offset_nanoseconds)?;
    let quotient = local_nanoseconds.div_euclid(quantum);
    let remainder = local_nanoseconds.rem_euclid(quantum);
    let tie = remainder * ROUNDING_TIE_FACTOR == quantum;
    let above_tie = remainder * ROUNDING_TIE_FACTOR > quantum;
    let round_up = match rounding_mode {
        "trunc" | "floor" => false,
        "ceil" | "expand" => remainder != 0,
        "halfExpand" | "halfCeil" => remainder * ROUNDING_TIE_FACTOR >= quantum,
        "halfFloor" => above_tie,
        "halfTrunc" => above_tie || tie && local_nanoseconds < 0,
        "halfEven" => above_tie || tie && quotient % ROUNDING_TIE_FACTOR != 0,
        _ => return None,
    };
    quotient
        .checked_add(i128::from(round_up))?
        .checked_mul(quantum)?
        .checked_sub(offset_nanoseconds)
}

pub(super) fn round_zoned_date_time_day(
    epoch_nanoseconds: i128,
    time_zone: &str,
    rounding_mode: &str,
) -> Option<i128> {
    let (start, next) = zoned_date_time_day_bounds(epoch_nanoseconds, time_zone)?;
    let day_length = next.checked_sub(start)?.max(NANOSECOND);
    let elapsed = epoch_nanoseconds.saturating_sub(start).clamp(0, day_length);
    let elapsed_twice = elapsed.checked_mul(ROUNDING_TIE_FACTOR)?;
    let round_up = match rounding_mode {
        "trunc" | "floor" => false,
        "ceil" | "expand" => elapsed != 0,
        "halfExpand" | "halfCeil" => elapsed_twice >= day_length,
        "halfFloor" | "halfTrunc" | "halfEven" => elapsed_twice > day_length,
        _ => return None,
    };
    Some(if round_up { next } else { start })
}

