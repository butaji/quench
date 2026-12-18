use super::*;
use crate::dispatch::temporal::NowNative;
use crate::temporal_plain_date_time_conversion::TIME_FIELD_COUNT;

use quench_runtime::host::{CapabilityId, HostContext};
use quench_runtime::units::NANOSECONDS_PER_MILLISECOND;

#[quench_macros::ext(TemporalNowVm)]
impl Vm {
    fn install_temporal_now(
        &mut self,
        p: &ResidualProgram,
        temporal: Value,
    ) -> Result<(), JsError> {
        let now = self.object();
        for (name, native) in [
            (quench_runtime::static_atom!("instant"), Native::TemporalNowInstant),
            (quench_runtime::static_atom!("plainDateISO"), Native::TemporalNowPlainDateISO),
            (quench_runtime::static_atom!("plainDateTimeISO"), Native::TemporalNowPlainDateTimeISO),
            (quench_runtime::static_atom!("plainTimeISO"), Native::TemporalNowPlainTimeISO),
            (quench_runtime::static_atom!("timeZoneId"), Native::TemporalNowTimeZoneId),
            (quench_runtime::static_atom!("zonedDateTimeISO"), Native::TemporalNowZonedDateTimeISO),
        ] {
            self.set_builtin_named(p, now, name, native)?;
        }
        self.install_temporal_to_string_tag(now, "Now")?;
        self.set_builtin_value_named(temporal, quench_runtime::static_atom!("Now"), now)
    }

    pub(super) fn temporal_now_native(
        &mut self,
        p: &ResidualProgram,
        call: NowNative,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            NowNative::TimeZoneId => Ok(self.allocate_string("UTC".into())),
            NowNative::Instant => {
                let epoch_nanoseconds = self.current_epoch_nanoseconds(p)?;
                let constructor = self.temporal_intrinsic(p, "Instant")?;
                self.make_temporal_instant(p, epoch_nanoseconds, constructor)
            }
            NowNative::PlainDateISO => {
                let (_, _, fields) = self.temporal_now_reading(p, args)?;
                let constructor = self.temporal_intrinsic(p, "PlainDate")?;
                self.temporal_plain_date_construct(p, &date_args(fields), constructor)
            }
            NowNative::PlainDateTimeISO => {
                let (_, _, fields) = self.temporal_now_reading(p, args)?;
                let constructor = self.temporal_intrinsic(p, "PlainDateTime")?;
                let args: Vec<Value> = date_args(fields)
                    .iter()
                    .chain(&time_args(fields))
                    .copied()
                    .collect();
                self.temporal_plain_date_time_construct(p, &args, constructor)
            }
            NowNative::PlainTimeISO => {
                let (_, _, fields) = self.temporal_now_reading(p, args)?;
                self.temporal_plain_time_construct(p, &time_args(fields))
            }
            NowNative::ZonedDateTimeISO => {
                let (epoch_nanoseconds, timezone, _) = self.temporal_now_reading(p, args)?;
                self.temporal_now_zoned_date_time(p, epoch_nanoseconds, timezone)
            }
        }
    }

    /// The current epoch, the time zone the call names (UTC by default) and the zoned fields of
    /// that epoch in that zone.
    fn temporal_now_reading(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<(i128, String, [i32; 9]), JsError> {
        let epoch_nanoseconds = self.current_epoch_nanoseconds(p)?;
        let timezone = match args.first().copied().unwrap_or(Value::UNDEFINED) {
            value if value.is_undefined() => "UTC".to_owned(),
            value => self.temporal_timezone_id(p, value)?,
        };
        let fields =
            crate::temporal_zoned_date_time::zoned_date_time_fields(epoch_nanoseconds, &timezone)
                .ok_or_else(|| self.range_error(p, "Invalid current time".into()))?;
        Ok((epoch_nanoseconds, timezone, fields))
    }

    fn current_epoch_nanoseconds(&mut self, p: &ResidualProgram) -> Result<i128, JsError> {
        let milliseconds =
            HostContext::new(&mut *self.host).invoke(CapabilityId::ClockMillis, None);
        if !milliseconds.is_finite() {
            return Err(self.range_error(p, "Invalid current time".into()));
        }
        Ok(milliseconds.trunc() as i128 * NANOSECONDS_PER_MILLISECOND)
    }

    fn temporal_now_zoned_date_time(
        &mut self,
        p: &ResidualProgram,
        epoch_nanoseconds: i128,
        timezone: String,
    ) -> Result<Value, JsError> {
        let constructor = self.temporal_intrinsic(p, "ZonedDateTime")?;
        let args = [
            self.allocate_cell(Cell::bigint(epoch_nanoseconds.into())),
            self.allocate_string(timezone.into()),
        ];
        self.temporal_zoned_date_time_construct(p, &args, constructor)
    }
}

/// The zoned fields are the year, month and day, then the hour to nanosecond.
const DATE_FIELD_COUNT: usize = 3;

/// The year, month and day of zoned fields, as number values.
fn date_args(fields: [i32; 9]) -> [Value; DATE_FIELD_COUNT] {
    std::array::from_fn(|index| Value::number(f64::from(fields[index])))
}

/// The hour to nanosecond of zoned fields, as number values.
fn time_args(fields: [i32; 9]) -> [Value; TIME_FIELD_COUNT] {
    std::array::from_fn(|index| Value::number(f64::from(fields[DATE_FIELD_COUNT + index])))
}
