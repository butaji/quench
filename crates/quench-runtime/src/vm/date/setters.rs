//! Date builtins: setters.

use super::*;

impl Vm {
    pub(super) fn date_setter(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Result<Option<f64>, JsError> {
        if native == Native::DateSetTime {
            let input = self.to_number(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
            let value = time_clip(input);
            self.store_date_time(receiver, value);
            return Ok(Some(value));
        }
        let Some(setter) = DateSetter::from_native(native) else {
            return Ok(None);
        };
        let current = match self.heap.get(receiver) {
            Some(Cell::Date { milliseconds, .. }) => *milliseconds,
            _ => {
                return Err(
                    self.type_error(p, "Date method called on incompatible receiver".into())
                );
            }
        };
        let values = args
            .iter()
            .copied()
            .take(setter.maximum_arguments)
            .map(|value| self.to_number(p, value))
            .collect::<Result<Vec<_>, _>>()?;
        if current.is_nan() && !setter.recovers_invalid_date {
            return Ok(Some(f64::NAN));
        }
        let base_time = if current.is_nan() {
            EPOCH_MILLISECONDS
        } else {
            current
        };
        let parts = if setter.utc || current.is_nan() {
            date_parts_utc(base_time)
        } else {
            date_parts_local(base_time)
        };
        let Some(parts) = parts else {
            self.store_date_time(receiver, f64::NAN);
            return Ok(Some(f64::NAN));
        };
        let mut components = parts.as_components();
        for (index, value) in values.iter().copied().enumerate() {
            let destination = setter.start_component + index;
            if let Some(component) = components.get_mut(destination) {
                *component = value;
            }
        }
        if values.len() < setter.required_arguments {
            components[setter.start_component] = f64::NAN;
        }
        if setter.legacy_year && !components[YEAR_COMPONENT].is_finite() {
            self.store_date_time(receiver, f64::NAN);
            return Ok(Some(f64::NAN));
        }
        if setter.legacy_year {
            let year = crate::units::to_int32(components[YEAR_COMPONENT]);
            components[YEAR_COMPONENT] = if (0..=LEGACY_DATE_YEAR_MAX_INT).contains(&year) {
                f64::from(year + LEGACY_DATE_YEAR_OFFSET)
            } else {
                f64::from(year)
            };
        }
        let value = make_date_milliseconds(components, setter.utc);
        self.store_date_time(receiver, value);
        Ok(Some(value))
    }
}
