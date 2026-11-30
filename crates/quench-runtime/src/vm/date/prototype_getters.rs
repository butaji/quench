//! Date builtins: prototype getters.

use super::*;

impl Vm {
    pub(in crate::vm) fn date_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if matches!(
            native,
            Native::DateToLocaleString
                | Native::DateToLocaleDateString
                | Native::DateToLocaleTimeString
        ) {
            return layer_hooks::date_to_locale_string(self, p, native, this, args);
        }
        if native == Native::DateToJSON {
            return self.date_to_json(p, this);
        }
        if native == Native::DateToPrimitive {
            return self.date_to_primitive(p, this, args);
        }
        let Some(Cell::Date { milliseconds, .. }) = self.heap.get(this) else {
            return Err(self.type_error(p, "Date method called on incompatible receiver".into()));
        };
        let milliseconds = *milliseconds;
        if let Some(value) = self.date_setter(p, native, this, args)? {
            return Ok(Value::number(value));
        }
        if let Some(value) = date_getter(native, milliseconds) {
            return Ok(Value::number(value));
        }
        match native {
            Native::DateToString if !milliseconds.is_finite() => {
                Ok(self.heap.alloc_string("Invalid Date".into()))
            }
            Native::DateToDateString => Ok(self
                .heap
                .alloc_string(format_date_date_string(milliseconds).into())),
            Native::DateToTimeString => Ok(self
                .heap
                .alloc_string(format_date_time_string(milliseconds).into())),
            Native::DateToLocaleDateString | Native::DateToLocaleTimeString => {
                if !milliseconds.is_finite() {
                    return Ok(self.heap.alloc_string("Invalid Date".into()));
                }
                let Some(date) = date_local(milliseconds) else {
                    return Ok(self.heap.alloc_string("Invalid Date".into()));
                };
                let text = if native == Native::DateToLocaleDateString {
                    format!("{} {}, {}", date.month(), date.day(), date.year())
                } else {
                    format!(
                        "{:02}:{:02}:{:02}",
                        date.hour(),
                        date.minute(),
                        date.second()
                    )
                };
                Ok(self.heap.alloc_string(text.into()))
            }
            Native::DateToUTCString if !milliseconds.is_finite() => {
                Ok(self.heap.alloc_string("Invalid Date".into()))
            }
            Native::DateToUTCString => {
                let Some(date) = date_utc(milliseconds) else {
                    return Err(JsError("Invalid time value".into()));
                };
                let text = date.format("%a, %d %b %Y %H:%M:%S GMT").to_string();
                Ok(self.heap.alloc_string(text.into()))
            }
            Native::DateToLocaleString => {
                let Some(date) = date_local(milliseconds) else {
                    return Ok(self.heap.alloc_string("Invalid Date".into()));
                };
                let text = format!(
                    "{} {}, {} {:02}:{:02}:{:02}",
                    date.month(),
                    date.day(),
                    date.year(),
                    date.hour(),
                    date.minute(),
                    date.second(),
                );
                Ok(self.heap.alloc_string(text.into()))
            }
            Native::DateToString => Ok(self
                .heap
                .alloc_string(format_date_string(milliseconds).into())),
            Native::DateToISOString | Native::DateToJSON => {
                if !milliseconds.is_finite() {
                    return Err(self.range_error(p, "Invalid time value".into()));
                }
                let text = format_date_iso(milliseconds)
                    .ok_or_else(|| self.range_error(p, "Invalid time value".into()))?;
                Ok(self.heap.alloc_string(text.into()))
            }
            Native::DateToTemporalInstant => {
                if !milliseconds.is_finite() {
                    return Err(self.range_error(p, "Invalid time value".into()));
                }
                let nanoseconds = (milliseconds.trunc() as i128)
                    .checked_mul(INSTANT_NANOSECONDS_PER_MILLISECOND)
                    .ok_or_else(|| self.range_error(p, "Invalid time value".into()))?;
                let constructor = layer_hooks::temporal_instant_constructor(self, p)?;
                layer_hooks::make_temporal_instant(self, p, nanoseconds, constructor)
            }
            _ => Err(JsError("invalid Date native".into())),
        }
    }

    /// A Date getter's call on a Date (`date_reads`), which raises nothing; `None` for any
    /// other receiver, whose TypeError the general call raises.
    pub fn plain_date_get(&self, native: Native, receiver: Value) -> Option<Value> {
        let Some(Cell::Date { milliseconds, .. }) = self.heap.get(receiver) else {
            return None;
        };
        date_getter(native, *milliseconds).map(Value::number)
    }
}
