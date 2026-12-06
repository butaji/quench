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
        if let Some(result) = self.date_native_without_receiver(p, native, this, args) {
            return result;
        }
        let Some(Cell::Date { milliseconds, .. }) = self.core.heap.get(this) else {
            return Err(self.type_error(p, "Date method called on incompatible receiver".into()));
        };
        let milliseconds = *milliseconds;
        if let Some(value) = self.date_setter(p, native, this, args)? {
            return Ok(Value::number(value));
        }
        if let Some(value) = date_getter(native, milliseconds) {
            return Ok(Value::number(value));
        }
        self.date_formatted(p, native, milliseconds)
    }

    /// The Date methods that read `this` themselves, or need no Date receiver: the locale forms, `toJSON` and
    /// `@@toPrimitive`. `None` for every other method.
    fn date_native_without_receiver(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        match native {
            Native::DateToLocaleString
            | Native::DateToLocaleDateString
            | Native::DateToLocaleTimeString => Some(layer_hooks::date_to_locale_string(
                self, p, native, this, args,
            )),
            Native::DateToJSON => Some(self.date_to_json(p, this)),
            Native::DateToPrimitive => Some(self.date_to_primitive(p, this, args)),
            _ => None,
        }
    }

    /// The string and Temporal forms of a Date's time value.
    fn date_formatted(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        milliseconds: f64,
    ) -> Result<Value, JsError> {
        match native {
            Native::DateToISOString | Native::DateToJSON => self.date_iso_string(p, milliseconds),
            Native::DateToTemporalInstant => self.date_temporal_instant(p, milliseconds),
            _ => {
                let text = date_text(native, milliseconds)?;
                Ok(self.core.heap.alloc_string(text.into()))
            }
        }
    }

    /// `toISOString`: the ISO text of a finite time, else the RangeError the spec raises.
    fn date_iso_string(
        &mut self,
        p: &ResidualProgram,
        milliseconds: f64,
    ) -> Result<Value, JsError> {
        if !milliseconds.is_finite() {
            return Err(self.range_error(p, "Invalid time value".into()));
        }
        let text = format_date_iso(milliseconds)
            .ok_or_else(|| self.range_error(p, "Invalid time value".into()))?;
        Ok(self.core.heap.alloc_string(text.into()))
    }

    /// `toTemporalInstant`: a Temporal.Instant of the finite time, in nanoseconds.
    fn date_temporal_instant(
        &mut self,
        p: &ResidualProgram,
        milliseconds: f64,
    ) -> Result<Value, JsError> {
        if !milliseconds.is_finite() {
            return Err(self.range_error(p, "Invalid time value".into()));
        }
        let nanoseconds = (milliseconds.trunc() as i128)
            .checked_mul(INSTANT_NANOSECONDS_PER_MILLISECOND)
            .ok_or_else(|| self.range_error(p, "Invalid time value".into()))?;
        let constructor = layer_hooks::temporal_instant_constructor(self, p)?;
        layer_hooks::make_temporal_instant(self, p, nanoseconds, constructor)
    }

    /// A Date getter's call on a Date (`date_reads`), which raises nothing; `None` for any
    /// other receiver, whose TypeError the general call raises.
    pub fn plain_date_get(&self, native: Native, receiver: Value) -> Option<Value> {
        let Some(Cell::Date { milliseconds, .. }) = self.core.heap.get(receiver) else {
            return None;
        };
        date_getter(native, *milliseconds).map(Value::number)
    }
}

/// The text of a Date's string forms (`toString` and its siblings, the locale forms and `toUTCString`).
fn date_text(native: Native, milliseconds: f64) -> Result<String, JsError> {
    match native {
        Native::DateToString if !milliseconds.is_finite() => Ok("Invalid Date".into()),
        Native::DateToString => Ok(format_date_string(milliseconds)),
        Native::DateToDateString => Ok(format_date_date_string(milliseconds)),
        Native::DateToTimeString => Ok(format_date_time_string(milliseconds)),
        Native::DateToLocaleDateString | Native::DateToLocaleTimeString => {
            Ok(date_locale_part(native, milliseconds))
        }
        Native::DateToLocaleString => Ok(date_locale_string(milliseconds)),
        Native::DateToUTCString => date_utc_string(milliseconds),
        _ => Err(JsError("invalid Date native".into())),
    }
}

/// The date or the time of the local locale form, `Invalid Date` where the time has none.
fn date_locale_part(native: Native, milliseconds: f64) -> String {
    if !milliseconds.is_finite() {
        return "Invalid Date".into();
    }
    let Some(date) = date_local(milliseconds) else {
        return "Invalid Date".into();
    };
    if native == Native::DateToLocaleDateString {
        format!("{} {}, {}", date.month(), date.day(), date.year())
    } else {
        format!(
            "{:02}:{:02}:{:02}",
            date.hour(),
            date.minute(),
            date.second()
        )
    }
}

/// `toLocaleString`: the local date and time, `Invalid Date` where the time has none.
fn date_locale_string(milliseconds: f64) -> String {
    let Some(date) = date_local(milliseconds) else {
        return "Invalid Date".into();
    };
    format!(
        "{} {}, {} {:02}:{:02}:{:02}",
        date.month(),
        date.day(),
        date.year(),
        date.hour(),
        date.minute(),
        date.second(),
    )
}

/// `toUTCString`: the UTC text, `Invalid Date` for a non-finite time, and an error for a time UTC cannot show.
fn date_utc_string(milliseconds: f64) -> Result<String, JsError> {
    if !milliseconds.is_finite() {
        return Ok("Invalid Date".into());
    }
    let Some(date) = date_utc(milliseconds) else {
        return Err(JsError("Invalid time value".into()));
    };
    Ok(date.format("%a, %d %b %Y %H:%M:%S GMT").to_string())
}
