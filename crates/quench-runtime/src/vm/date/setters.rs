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
        let current = match self.core.heap.get(receiver) {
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
        let value = setter_time_value(&setter, current, &values);
        self.store_date_time(receiver, value);
        Ok(Some(value))
    }
}

/// The time value a setter stores over `current` with its converted `values`. Each step that cannot
/// produce a time yields NaN, which the setter stores as the invalid Date.
fn setter_time_value(setter: &DateSetter, current: f64, values: &[f64]) -> f64 {
    let Some(parts) = setter_base_parts(setter, current) else {
        return f64::NAN;
    };
    let mut components = parts.as_components();
    apply_setter_arguments(setter, &mut components, values);
    if setter.legacy_year {
        if !components[YEAR_COMPONENT].is_finite() {
            return f64::NAN;
        }
        components[YEAR_COMPONENT] = legacy_year_component(components[YEAR_COMPONENT]);
    }
    make_date_milliseconds(components, setter.utc)
}

/// The broken-down time a setter edits: the current time, or for an invalid Date the epoch, read in UTC
/// when the setter is UTC or the Date was invalid.
fn setter_base_parts(setter: &DateSetter, current: f64) -> Option<DateParts> {
    let base_time = if current.is_nan() {
        EPOCH_MILLISECONDS
    } else {
        current
    };
    if setter.utc || current.is_nan() {
        date_parts_utc(base_time)
    } else {
        date_parts_local(base_time)
    }
}

/// Overwrites, from the setter's first component, the components its arguments name. A missing required
/// argument makes the setter's first component NaN.
fn apply_setter_arguments(
    setter: &DateSetter,
    components: &mut [f64; DATE_COMPONENT_COUNT],
    values: &[f64],
) {
    for (index, value) in values.iter().copied().enumerate() {
        let destination = setter.start_component + index;
        if let Some(component) = components.get_mut(destination) {
            *component = value;
        }
    }
    if values.len() < setter.required_arguments {
        components[setter.start_component] = f64::NAN;
    }
}

/// The year a legacy setter stores: a year in `0..=LEGACY_DATE_YEAR_MAX_INT` is read as a two-digit year of
/// the 1900s, any other year as it is.
fn legacy_year_component(year: f64) -> f64 {
    let year = crate::units::to_int32(year);
    if (0..=LEGACY_DATE_YEAR_MAX_INT).contains(&year) {
        f64::from(year + LEGACY_DATE_YEAR_OFFSET)
    } else {
        f64::from(year)
    }
}
