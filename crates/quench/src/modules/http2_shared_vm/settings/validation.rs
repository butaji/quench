//! Validation of the settings object form (`validateSettings`): the numeric ranges and boolean
//! shape of each field, and the `customSettings` map.

use super::super::throw;
use super::*;

pub(super) fn invalid_setting(
    c: &mut Context<'_>,
    name: &str,
    value: RootId,
    range: Option<(f64, f64)>,
) -> RootedError {
    let shown = match c.to_string(value) {
        Ok(shown) => shown,
        Err(error) => return error,
    };
    let fault = if range.is_some() {
        Fault::InvalidSettingRange
    } else {
        Fault::InvalidSettingValue
    };
    let error = match fault.error(c, &[name, &shown]) {
        Ok(error) => error,
        Err(error) => return error,
    };
    let fields = (|| {
        put(c, error, "actual", value)?;
        if let Some((minimum, maximum)) = range {
            put_number(c, error, "min", minimum)?;
            put_number(c, error, "max", maximum)?;
        }
        Ok::<_, RootedError>(())
    })();
    match fields {
        Ok(()) => c.throw(error),
        Err(failure) => failure,
    }
}

fn assert_within_range(
    c: &mut Context<'_>,
    name: &str,
    value: RootId,
    minimum: f64,
    maximum: f64,
) -> Result<(), RootedError> {
    if is_undefined(c, value) {
        return Ok(());
    }
    match c.rooted_value(value).and_then(|value| value.as_number()) {
        Some(number) if number >= minimum && number <= maximum => Ok(()),
        _ => Err(invalid_setting(c, name, value, Some((minimum, maximum)))),
    }
}

/// The `customSettings` object: at most `MAX_ADDITIONAL_SETTINGS` entries, each identifier and
/// value in range.
pub(super) fn assert_custom_settings(
    c: &mut Context<'_>,
    custom: RootId,
) -> Result<(), RootedError> {
    let keys = c.enumerable_own_keys_rooted(custom, false, true)?;
    if keys.len() > MAX_ADDITIONAL_SETTINGS {
        return Err(throw(c, Fault::TooManyCustomSettings, &[]));
    }
    for key in keys {
        let value = c.get_property_rooted(custom, key)?;
        let id = c.to_number(key)?;
        let id = c.number(id);
        assert_within_range(c, "customSettings:id", id, 0.0, MAX_SETTING_ID)?;
        let number = c.to_number(value)?;
        let number = c.number(number);
        assert_within_range(c, "customSettings:value", number, 0.0, MAX_INT)?;
    }
    Ok(())
}

/// Checks one standard field, and `maxHeaderSize` against the range of `maxHeaderListSize`.
pub(super) fn assert_field(
    c: &mut Context<'_>,
    settings: RootId,
    name: &str,
    shape: Shape,
) -> Result<(), RootedError> {
    let value = get(c, settings, name)?;
    assert_shape(c, name, value, shape)?;
    if name == "maxHeaderListSize" {
        let alias = get(c, settings, MAX_HEADER_SIZE)?;
        assert_within_range(
            c,
            MAX_HEADER_SIZE,
            alias,
            minimum_of(shape),
            maximum_of(shape),
        )?;
    }
    Ok(())
}

/// A field's value is in its numeric range or is a boolean; `undefined` always passes.
fn assert_shape(
    c: &mut Context<'_>,
    name: &str,
    value: RootId,
    shape: Shape,
) -> Result<(), RootedError> {
    match shape {
        Shape::Number { minimum, maximum } => assert_within_range(c, name, value, minimum, maximum),
        Shape::Boolean => {
            if is_undefined(c, value)
                || c.rooted_value(value)
                    .and_then(|value| value.as_bool())
                    .is_some()
            {
                return Ok(());
            }
            Err(invalid_setting(c, name, value, None))
        }
    }
}

fn minimum_of(shape: Shape) -> f64 {
    match shape {
        Shape::Number { minimum, .. } => minimum,
        Shape::Boolean => 0.0,
    }
}

fn maximum_of(shape: Shape) -> f64 {
    match shape {
        Shape::Number { maximum, .. } => maximum,
        Shape::Boolean => 1.0,
    }
}
