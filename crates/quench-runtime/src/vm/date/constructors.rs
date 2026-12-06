//! Date builtins: constructors.

use super::*;

impl Vm {
    pub(in crate::vm) fn date_call(&mut self) -> Result<Value, JsError> {
        let milliseconds =
            HostContext::new(&mut *self.core.host).invoke(CapabilityId::ClockMillis, None);
        Ok(self
            .heap
            .alloc_string(format_date_string(milliseconds).into()))
    }

    pub(in crate::vm) fn date_static_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::DateParse => {
                let text = self.to_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
                let millis = parse_date_string(&text);
                Ok(Value::number(millis))
            }
            Native::DateUTC => Ok(Value::number(date_utc_constructor_value(self, p, args)?)),
            _ => Err(JsError("invalid static Date native".into())),
        }
    }

    /// The time value of a `Date` built from its components in `args`: the year, month and the
    /// rest, each converted in turn.
    fn date_from_components(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<f64, JsError> {
        let mut parts = DEFAULT_DATE_COMPONENTS;
        for (index, value) in args.iter().take(DATE_COMPONENT_COUNT).enumerate() {
            parts[index] = self.to_number(p, *value)?;
        }
        parts[YEAR_COMPONENT] = parts[YEAR_COMPONENT].trunc();
        if (LEGACY_DATE_YEAR_MIN..=LEGACY_DATE_YEAR_MAX).contains(&parts[YEAR_COMPONENT]) {
            parts[YEAR_COMPONENT] += f64::from(LEGACY_DATE_YEAR_OFFSET);
        }
        Ok(make_date_milliseconds(parts, false))
    }

    pub(in crate::vm) fn date_construct_native(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let milliseconds = if args.len() < DATE_CONSTRUCTOR_MULTI_ARGUMENT_THRESHOLD {
            match args.first().copied() {
                None => {
                    HostContext::new(&mut *self.core.host).invoke(CapabilityId::ClockMillis, None)
                }
                Some(value) if matches!(self.core.heap.get(value), Some(Cell::Date { .. })) => {
                    match self.core.heap.get(value) {
                        Some(Cell::Date { milliseconds, .. }) => *milliseconds,
                        _ => unreachable!(),
                    }
                }
                Some(value) => {
                    let primitive = self.to_primitive(p, value, "default")?;
                    match self.core.heap.get(primitive) {
                        _ if let Some(text) = self.core.heap.string(primitive) => {
                            parse_date_string(text.host_string())
                        }
                        _ => time_clip(self.to_number(p, primitive)?),
                    }
                }
            }
        } else {
            self.date_from_components(p, args)?
        };
        // OrdinaryCreateFromConstructor(NewTarget, "%Date.prototype%") follows the time value,
        // so the object is born with its final prototype in NewTarget's realm.
        let prototype = self
            .native_constructor_prototype(p, new_target, Native::Date)?
            .unwrap_or(self.prototypes.object_proto);
        Ok(self.core.heap.alloc(Cell::Date {
            milliseconds,
            object: Box::new(Self::empty_object(prototype)),
        }))
    }
}
