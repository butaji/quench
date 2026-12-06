use super::*;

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
        if let Some(symbol) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
        {
            let tag = self.allocate_string("Temporal.Now".into());
            self.set_symbol_property(now, symbol, tag)?;
            self.set_property_attributes(
                now,
                PropertyKey::symbol(symbol),
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            );
        }
        self.set_builtin_value_named(temporal, "Now", now)
    }

    pub(super) fn temporal_now_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if native == Native::TemporalNowTimeZoneId {
            return Ok(self.allocate_string("UTC".into()));
        }
        let epoch_nanoseconds = self.current_epoch_nanoseconds(p)?;
        if native == Native::TemporalNowInstant {
            let constructor = self.temporal_instant_constructor(p)?;
            return self.make_temporal_instant(p, epoch_nanoseconds, constructor);
        }
        let timezone = match args.first().copied().unwrap_or(Value::UNDEFINED) {
            value if value.is_undefined() => "UTC".to_owned(),
            value => self.temporal_timezone_id(p, value)?,
        };
        let fields =
            crate::temporal_zoned_date_time::zoned_date_time_fields(epoch_nanoseconds, &timezone)
                .ok_or_else(|| self.range_error(p, "Invalid current time".into()))?;
        self.temporal_now_construct(p, native, epoch_nanoseconds, timezone, fields)
    }

    fn current_epoch_nanoseconds(&mut self, p: &ResidualProgram) -> Result<i128, JsError> {
        let milliseconds =
            HostContext::new(&mut *self.core.host).invoke(CapabilityId::ClockMillis, None);
        if !milliseconds.is_finite() {
            return Err(self.range_error(p, "Invalid current time".into()));
        }
        Ok(milliseconds.trunc() as i128 * NANOSECONDS_PER_MILLISECOND)
    }

    fn temporal_now_construct(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        epoch_nanoseconds: i128,
        timezone: String,
        fields: [i32; 9],
    ) -> Result<Value, JsError> {
        let [
            year,
            month,
            day,
            hour,
            minute,
            second,
            millisecond,
            microsecond,
            nanosecond,
        ] = fields;
        let date_args = [year, month, day].map(|v| Value::number(f64::from(v)));
        let time_args = [hour, minute, second, millisecond, microsecond, nanosecond]
            .map(|v| Value::number(f64::from(v)));
        match native {
            Native::TemporalNowPlainDateISO => {
                let constructor = self.temporal_plain_date_constructor(p)?;
                self.temporal_plain_date_construct(p, &date_args, constructor)
            }
            Native::TemporalNowPlainDateTimeISO => {
                let constructor = self.temporal_plain_date_time_constructor(p)?;
                let args: Vec<Value> = date_args.iter().chain(&time_args).copied().collect();
                self.temporal_plain_date_time_construct(p, &args, constructor)
            }
            Native::TemporalNowPlainTimeISO => self.temporal_plain_time_construct(p, &time_args),
            Native::TemporalNowZonedDateTimeISO => {
                self.temporal_now_zoned_date_time(p, epoch_nanoseconds, timezone)
            }
            _ => Err(self.type_error(p, "Invalid Temporal.Now method".into())),
        }
    }

    fn temporal_now_zoned_date_time(
        &mut self,
        p: &ResidualProgram,
        epoch_nanoseconds: i128,
        timezone: String,
    ) -> Result<Value, JsError> {
        let temporal_key = self.intern_atom("Temporal");
        let temporal = self.get_property(p, self.core.realm.globals, temporal_key)?;
        let constructor_key = self.intern_atom("ZonedDateTime");
        let constructor = self.get_property(p, temporal, constructor_key)?;
        let args = [
            self.allocate_cell(Cell::bigint(epoch_nanoseconds.into())),
            self.allocate_string(timezone.into()),
        ];
        self.temporal_zoned_date_time_construct(p, &args, constructor)
    }
}
