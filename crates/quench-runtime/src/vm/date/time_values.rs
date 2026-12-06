//! Date time values: the components of a `DateParts`, the `Date` constructor's value from its
//! arguments, and the reads a Date getter makes.

use super::*;

impl DateParts {
    pub(super) fn as_components(&self) -> [f64; DATE_COMPONENT_COUNT] {
        [
            f64::from(self.year),
            f64::from(self.month),
            f64::from(self.day),
            f64::from(self.hour),
            f64::from(self.minute),
            f64::from(self.second),
            f64::from(self.millisecond),
        ]
    }
}

pub(super) fn date_utc_constructor_value(
    vm: &mut Vm,
    p: &ResidualProgram,
    args: &[Value],
) -> Result<f64, JsError> {
    if args.is_empty() {
        return Ok(f64::NAN);
    }
    let mut components = DEFAULT_DATE_COMPONENTS;
    for (index, value) in args.iter().copied().take(DATE_COMPONENT_COUNT).enumerate() {
        components[index] = vm.to_number(p, value)?;
    }
    components[YEAR_COMPONENT] = components[YEAR_COMPONENT].trunc();
    if (LEGACY_DATE_YEAR_MIN..=LEGACY_DATE_YEAR_MAX).contains(&components[YEAR_COMPONENT]) {
        components[YEAR_COMPONENT] += f64::from(LEGACY_DATE_YEAR_OFFSET);
    }
    Ok(make_date_milliseconds(components, true))
}

/// Whether `native` is a Date getter (`date_getter`): it reads its receiver's time value and
/// the host's time zone rules, and runs no guest code.
#[inline]
pub const fn date_reads(native: Native) -> bool {
    matches!(
        native,
        Native::DateGetTime
            | Native::DateValueOf
            | Native::DateGetTimezoneOffset
            | Native::DateGetFullYear
            | Native::DateGetMonth
            | Native::DateGetDate
            | Native::DateGetDay
            | Native::DateGetHours
            | Native::DateGetMinutes
            | Native::DateGetSeconds
            | Native::DateGetMilliseconds
            | Native::DateGetUTCFullYear
            | Native::DateGetUTCMonth
            | Native::DateGetUTCDate
            | Native::DateGetUTCDay
            | Native::DateGetUTCHours
            | Native::DateGetUTCMinutes
            | Native::DateGetUTCSeconds
            | Native::DateGetUTCMilliseconds
            | Native::DateGetYear
    )
}
