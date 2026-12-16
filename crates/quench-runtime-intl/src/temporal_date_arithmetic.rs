use quench_temporal::Arithmetic;
use crate::intl_prelude::*;

pub(crate) const DURATION_YEARS_FIELD: usize = 0;
pub(crate) const DURATION_MONTHS_FIELD: usize = 1;
pub(crate) const DURATION_WEEKS_FIELD: usize = 2;
pub(crate) const DURATION_DAYS_FIELD: usize = 3;
pub(super) const DURATION_HOURS_FIELD: usize = 4;
pub(super) const DURATION_RECORD_FIELDS: usize = 10;
pub(super) use quench_runtime::units::DAYS_PER_WEEK;
pub(super) const NANOS_PER_DAY: i128 = 86_400_000_000_000;
/// Nanoseconds in one unit of each time field, from days (index 0) down to nanoseconds.
pub(crate) const TIME_NANOSECOND_SCALES: [i128; 7] = [
    86_400_000_000_000,
    3_600_000_000_000,
    60_000_000_000,
    1_000_000_000,
    1_000_000,
    1_000,
    1,
];

/// Balances `nanos` into the time fields `first..=last` (indices into `TIME_NANOSECOND_SCALES`),
/// largest first. The first field absorbs everything above its unit; fields outside the range are
/// zero. Truncates toward zero, so every field carries the sign of `nanos`.
pub(crate) fn balance_time(nanos: i128, first: usize, last: usize) -> [i128; 7] {
    let mut fields = [0; 7];
    let mut remainder = nanos;
    for index in first..=last {
        fields[index] = remainder / TIME_NANOSECOND_SCALES[index];
        remainder %= TIME_NANOSECOND_SCALES[index];
    }
    fields
}

/// Rounds `nanos` to a multiple of `quantum`, then balances it into the fields `first..=last`.
pub(crate) fn round_then_balance(
    nanos: i128,
    quantum: i128,
    mode: quench_temporal::RoundingMode,
    first: usize,
    last: usize,
) -> [i128; 7] {
    balance_time(
        quench_temporal::round_temporal_nanoseconds(nanos, quantum, mode) * quantum,
        first,
        last,
    )
}

/// The hour-through-nanosecond fields of nanoseconds since midnight, largest first.
pub(super) fn split_time_nanos(nanoseconds: i128) -> [i128; 6] {
    let [_, time @ ..] = balance_time(nanoseconds, 1, 6);
    time
}

/// The nanoseconds since midnight of six time fields, largest first.
pub(super) fn join_time_nanos<T: Copy + Into<i128>>(time: [T; 6]) -> i128 {
    time.into_iter()
        .zip(&TIME_NANOSECOND_SCALES[1..])
        .map(|(value, scale)| {
            let value: i128 = value.into();
            value * scale
        })
        .sum()
}

/// The nanoseconds of the duration fields from `first` (a `DURATION_*_FIELD` index) through
/// nanoseconds, each scaled by its unit.
pub(crate) fn duration_nanos_from(fields: &[f64; 10], first: usize) -> i128 {
    fields[first..]
        .iter()
        .zip(&TIME_NANOSECOND_SCALES[first - DURATION_DAYS_FIELD..])
        .map(|(value, scale)| *value as i128 * scale)
        .sum()
}

#[quench_macros::ext(TemporalDateArithmeticVm)]
impl Vm {
    /// The month a property bag names through `month`, `monthCode` or both, which must agree.
    pub(super) fn temporal_month(
        &mut self,
        p: &ResidualProgram,
        month: Option<i32>,
        month_code: Option<i32>,
    ) -> Result<i32, JsError> {
        match (month, month_code) {
            (Some(month), Some(code)) if month != code => {
                Err(self.range_error(p, "month and monthCode must agree".into()))
            }
            (Some(month), _) | (None, Some(month)) => Ok(month),
            (None, None) => Err(self.type_error(p, "Missing month".into())),
        }
    }

    pub(super) fn temporal_plain_date_arithmetic(
        &mut self,
        p: &ResidualProgram,
        operation: Arithmetic,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let mut duration =
            self.duration_record(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        match operation {
            Arithmetic::Add => {}
            Arithmetic::Subtract => duration.iter_mut().for_each(|field| *field = -*field),
        }
        self.validate_duration_fields(p, &duration)?;
        let overflow = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let overflow = self.plain_date_overflow(p, overflow)?;
        let (year, month, day, calendar) = self.temporal_plain_date_slots(p, this)?;
        let days = i64::try_from(
            duration[DURATION_DAYS_FIELD] as i128
                + duration_nanos_from(&duration, DURATION_HOURS_FIELD) / NANOS_PER_DAY,
        )
        .map_err(|_| self.range_error(p, "Invalid PlainDate".into()))?;
        let result = quench_intl::calendar_date_add(
            (year, month, day),
            (
                duration[DURATION_YEARS_FIELD] as i64,
                duration[DURATION_MONTHS_FIELD] as i64,
                duration[DURATION_WEEKS_FIELD] as i64,
                days,
            ),
            calendar,
            overflow,
        )
        .ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()))?;
        let result =
            crate::temporal_date::checked_iso_date(result.0, result.1 as i32, result.2 as i32)
                .ok_or_else(|| self.range_error(p, "Invalid PlainDate".into()))?;
        let constructor = self.temporal_intrinsic(p, "PlainDate")?;
        self.make_temporal_plain_date(p, result, calendar, constructor)
    }

}
