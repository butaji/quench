use super::*;
use crate::dispatch::temporal::NowNative;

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
            ("instant", Native::TemporalNowInstant),
            ("plainDateISO", Native::TemporalNowPlainDateISO),
            ("plainDateTimeISO", Native::TemporalNowPlainDateTimeISO),
            ("plainTimeISO", Native::TemporalNowPlainTimeISO),
            ("timeZoneId", Native::TemporalNowTimeZoneId),
            ("zonedDateTimeISO", Native::TemporalNowZonedDateTimeISO),
        ] {
            self.set_builtin_named(p, now, name, native)?;
        }
        if let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::ToStringTag) {
            let tag = self.allocate_string("Temporal.Now".into());
            self.set_symbol_property(now, symbol, tag)?;
            self.set_property_attributes(
                now,
                PropertyKey::symbol(symbol),
                PropertyAttributes::READ_ONLY,
            );
        }
        self.set_builtin_value_named(temporal, "Now", now)
    }

    pub(super) fn temporal_now_native(
        &mut self,
        p: &ResidualProgram,
        call: NowNative,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match call {
            NowNative::TemporalNowTimeZoneId => Ok(self.allocate_string("UTC".into())),
            NowNative::TemporalNowInstant => {
                let epoch_nanoseconds = self.current_epoch_nanoseconds(p)?;
                let constructor = self.temporal_instant_constructor(p)?;
                self.make_temporal_instant(p, epoch_nanoseconds, constructor)
            }
            NowNative::TemporalNowPlainDateISO => {
                let (_, _, fields) = self.temporal_now_reading(p, args)?;
                let constructor = self.temporal_plain_date_constructor(p)?;
                self.temporal_plain_date_construct(p, &date_args(fields), constructor)
            }
            NowNative::TemporalNowPlainDateTimeISO => {
                let (_, _, fields) = self.temporal_now_reading(p, args)?;
                let constructor = self.temporal_plain_date_time_constructor(p)?;
                let args: Vec<Value> = date_args(fields)
                    .iter()
                    .chain(&time_args(fields))
                    .copied()
                    .collect();
                self.temporal_plain_date_time_construct(p, &args, constructor)
            }
            NowNative::TemporalNowPlainTimeISO => {
                let (_, _, fields) = self.temporal_now_reading(p, args)?;
                self.temporal_plain_time_construct(p, &time_args(fields))
            }
            NowNative::TemporalNowZonedDateTimeISO => {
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
        let temporal_key = self.intern_atom("Temporal");
        let temporal = self.get_property(p, self.realm.globals, temporal_key)?;
        let constructor_key = self.intern_atom("ZonedDateTime");
        let constructor = self.get_property(p, temporal, constructor_key)?;
        let args = [
            self.allocate_cell(Cell::bigint(epoch_nanoseconds.into())),
            self.allocate_string(timezone.into()),
        ];
        self.temporal_zoned_date_time_construct(p, &args, constructor)
    }
}

/// The zoned fields are the year, month and day, then the hour to nanosecond.
const DATE_FIELD_COUNT: usize = 3;
const TIME_FIELD_COUNT: usize = 6;

/// The year, month and day of zoned fields, as number values.
fn date_args(fields: [i32; 9]) -> [Value; DATE_FIELD_COUNT] {
    std::array::from_fn(|index| Value::number(f64::from(fields[index])))
}

/// The hour to nanosecond of zoned fields, as number values.
fn time_args(fields: [i32; 9]) -> [Value; TIME_FIELD_COUNT] {
    std::array::from_fn(|index| Value::number(f64::from(fields[DATE_FIELD_COUNT + index])))
}
