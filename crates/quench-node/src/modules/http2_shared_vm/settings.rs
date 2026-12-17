//! Settings as JavaScript sees them (lib/internal/http2/util.js): the object form, its
//! validation, the SETTINGS entries it submits, and the packed `HTTP2-Settings` form.

use super::connection::Settings;
use super::faults::Fault;
use super::frame::{self, SettingId};
use super::MAX_INT;
use crate::modules::js::{get, is_undefined, put, Context, Outcome};
use crate::modules::stream_shared_vm::{put_bool, put_number};
use quench_runtime::{RootId, RootedError};

#[path = "settings/validation.rs"]
mod validation;
use crate::modules::node_errors_shared_vm::ensure;
use validation::{assert_custom_settings, assert_field, invalid_setting};

/// Node's `MAX_ADDITIONAL_SETTINGS`.
pub(super) const MAX_ADDITIONAL_SETTINGS: usize = 10;
/// The largest settings identifier.
const MAX_SETTING_ID: f64 = u16::MAX as f64;

/// How a setting appears in the object form.
#[derive(Clone, Copy)]
enum Shape {
    Number { minimum: f64, maximum: f64 },
    Boolean,
}

/// The object form's numeric and boolean settings, by property name and identifier.
const FIELDS: [(&str, SettingId, Shape); 7] = [
    (
        "headerTableSize",
        SettingId::HeaderTableSize,
        Shape::Number {
            minimum: 0.0,
            maximum: MAX_INT,
        },
    ),
    (
        "initialWindowSize",
        SettingId::InitialWindowSize,
        Shape::Number {
            minimum: 0.0,
            maximum: frame::MAX_WINDOW as f64,
        },
    ),
    (
        "maxFrameSize",
        SettingId::MaxFrameSize,
        Shape::Number {
            minimum: frame::MIN_MAX_FRAME_SIZE as f64,
            maximum: frame::MAX_MAX_FRAME_SIZE as f64,
        },
    ),
    (
        "maxConcurrentStreams",
        SettingId::MaxConcurrentStreams,
        Shape::Number {
            minimum: 0.0,
            maximum: MAX_INT,
        },
    ),
    (
        "maxHeaderListSize",
        SettingId::MaxHeaderListSize,
        Shape::Number {
            minimum: 0.0,
            maximum: MAX_INT,
        },
    ),
    ("enablePush", SettingId::EnablePush, Shape::Boolean),
    (
        "enableConnectProtocol",
        SettingId::EnableConnectProtocol,
        Shape::Boolean,
    ),
];
/// `maxHeaderSize`, an alias of `maxHeaderListSize`.
const MAX_HEADER_SIZE: &str = "maxHeaderSize";

/// `validateSettings(settings)`.
pub(super) fn validate(c: &mut Context<'_>, settings: RootId) -> Result<(), RootedError> {
    if is_undefined(c, settings) {
        return Ok(());
    }
    let custom = get(c, settings, "customSettings")?;
    super::assert_is_object(c, custom, "customSettings", "Number")?;
    if c.truthy_rooted(custom)? {
        assert_custom_settings(c, custom)?;
    }
    for (name, _, shape) in FIELDS {
        assert_field(c, settings, name, shape)?;
    }
    Ok(())
}

/// `updateSettingsBuffer(settings)`: the entries a SETTINGS frame of `settings` lists, in
/// identifier order, then its custom settings.
pub(super) fn entries(
    c: &mut Context<'_>,
    settings: RootId,
) -> Result<Vec<(u16, u32)>, RootedError> {
    let mut known: Vec<(SettingId, u32)> = Vec::new();
    let mut custom: Vec<(u16, u32)> = Vec::new();
    let custom_settings = get(c, settings, "customSettings")?;
    if c.is_object_rooted(custom_settings)? {
        collect_custom_entries(c, custom_settings, &mut known, &mut custom)?;
    }
    for (name, id, shape) in FIELDS {
        let value = get(c, settings, name)?;
        let value = effective_field(c, settings, id, value)?;
        if let Some(entry) = field_wire_value(c, shape, value) {
            known.retain(|(existing, _)| *existing != id);
            known.push((id, entry));
        }
    }
    Ok(ordered_entries(known, custom))
}

/// Routes every `customSettings` entry: standard identifiers into `known`, the rest into `custom`.
fn collect_custom_entries(
    c: &mut Context<'_>,
    custom_settings: RootId,
    known: &mut Vec<(SettingId, u32)>,
    custom: &mut Vec<(u16, u32)>,
) -> Result<(), RootedError> {
    for key in c.enumerable_own_keys_rooted(custom_settings, false, true)? {
        collect_custom_entry(c, custom_settings, key, known, custom)?;
    }
    Ok(())
}

/// One `customSettings` entry; a non-numeric value is skipped.
fn collect_custom_entry(
    c: &mut Context<'_>,
    custom_settings: RootId,
    key: RootId,
    known: &mut Vec<(SettingId, u32)>,
    custom: &mut Vec<(u16, u32)>,
) -> Result<(), RootedError> {
    let value = c.get_property_rooted(custom_settings, key)?;
    let Some(value) = c.rooted_value(value).and_then(|value| value.as_number()) else {
        return Ok(());
    };
    let id = c.to_number(key)?;
    assert_custom_number(c, id, MAX_SETTING_ID)?;
    assert_custom_number(c, value, MAX_INT)?;
    match SettingId::from_wire(id as u16) {
        Some(known_id) => known.push((known_id, value as u32)),
        None => record_custom(c, custom, id, value as u32)?,
    }
    Ok(())
}

/// Node's range check for a custom identifier or value: a number in `(0, maximum]`.
fn assert_custom_number(c: &mut Context<'_>, number: f64, maximum: f64) -> Result<(), RootedError> {
    if number.is_nan() || number <= 0.0 || number > maximum {
        let value = c.number(number);
        return Err(invalid_setting(
            c,
            "Range Error",
            value,
            Some((0.0, maximum)),
        ));
    }
    Ok(())
}

/// Records a non-standard entry: a repeated identifier overwrites its value, and a new one past
/// `MAX_ADDITIONAL_SETTINGS` throws.
fn record_custom(
    c: &mut Context<'_>,
    custom: &mut Vec<(u16, u32)>,
    id: f64,
    value: u32,
) -> Result<(), RootedError> {
    match custom
        .iter()
        .position(|(existing, _)| f64::from(*existing) == id)
    {
        Some(index) => custom[index].1 = value,
        None if custom.len() == MAX_ADDITIONAL_SETTINGS => {
            return Err(super::throw(c, Fault::TooManyCustomSettings, &[]));
        }
        None => custom.push((id as u16, value)),
    }
    Ok(())
}

/// The value a standard field submits. `maxHeaderListSize` also takes `maxHeaderSize`: a number
/// wins, and a differing alias set alongside it warns.
fn effective_field(
    c: &mut Context<'_>,
    settings: RootId,
    id: SettingId,
    value: RootId,
) -> Result<RootId, RootedError> {
    if id != SettingId::MaxHeaderListSize {
        return Ok(value);
    }
    let alias = get(c, settings, MAX_HEADER_SIZE)?;
    if !is_undefined(c, alias) && !c.strict_equal_rooted(alias, value)? {
        super::emit_warning(
            c,
            "settings.maxHeaderSize overwrite settings.maxHeaderListSize",
            None,
        )?;
        Ok(alias)
    } else if c
        .rooted_value(value)
        .and_then(|value| value.as_number())
        .is_some()
    {
        Ok(value)
    } else {
        Ok(alias)
    }
}

/// The wire value of a standard field: a number truncated to `u32`, or a boolean as 0 or 1.
fn field_wire_value(c: &mut Context<'_>, shape: Shape, value: RootId) -> Option<u32> {
    match shape {
        Shape::Number { .. } => c
            .rooted_value(value)
            .and_then(|value| value.as_number())
            .map(|value| value as u32),
        Shape::Boolean => c
            .rooted_value(value)
            .and_then(|value| value.as_bool())
            .map(u32::from),
    }
}

/// The standard entries in identifier order, then the custom entries in arrival order.
fn ordered_entries(mut known: Vec<(SettingId, u32)>, custom: Vec<(u16, u32)>) -> Vec<(u16, u32)> {
    known.sort_by_key(|(id, _)| *id as u16);
    let mut list: Vec<(u16, u32)> = known
        .into_iter()
        .map(|(id, value)| (id as u16, value))
        .collect();
    list.extend(custom);
    list
}

/// The object form's first five properties, in Node's order.
fn put_leading_fields(
    c: &mut Context<'_>,
    holder: RootId,
    settings: &Settings,
) -> Result<(), RootedError> {
    put_number(
        c,
        holder,
        "headerTableSize",
        f64::from(settings.header_table_size),
    )?;
    put_bool(c, holder, "enablePush", settings.enable_push)?;
    put_number(
        c,
        holder,
        "initialWindowSize",
        f64::from(settings.initial_window_size),
    )?;
    put_number(
        c,
        holder,
        "maxFrameSize",
        f64::from(settings.max_frame_size),
    )?;
    put_number(
        c,
        holder,
        "maxConcurrentStreams",
        f64::from(settings.max_concurrent_streams),
    )?;
    Ok(())
}

/// `getSettings(session, remote)`'s object.
pub(super) fn object(c: &mut Context<'_>, settings: &Settings) -> Outcome {
    let object = c.object_rooted()?;
    put_leading_fields(c, object, settings)?;
    put_number(
        c,
        object,
        "maxHeaderListSize",
        f64::from(settings.max_header_list_size),
    )?;
    put_number(
        c,
        object,
        MAX_HEADER_SIZE,
        f64::from(settings.max_header_list_size),
    )?;
    put_bool(
        c,
        object,
        "enableConnectProtocol",
        settings.enable_connect_protocol,
    )?;
    Ok(object)
}

/// `http2.getDefaultSettings()`: Node's defaults, on a null-prototype object.
pub(super) fn default_settings(c: &mut Context<'_>) -> Outcome {
    let defaults = Settings {
        max_header_list_size: super::DEFAULT_MAX_HEADER_LIST_SIZE,
        ..Settings::INITIAL
    };
    let holder = c.null_object_rooted()?;
    put_leading_fields(c, holder, &defaults)?;
    put_number(
        c,
        holder,
        MAX_HEADER_SIZE,
        f64::from(defaults.max_header_list_size),
    )?;
    put_number(
        c,
        holder,
        "maxHeaderListSize",
        f64::from(defaults.max_header_list_size),
    )?;
    put_bool(
        c,
        holder,
        "enableConnectProtocol",
        defaults.enable_connect_protocol,
    )?;
    Ok(holder)
}

/// `http2.getPackedSettings(settings)`: the SETTINGS payload of the standard settings.
/// Like Node's binding, it yields `undefined` when custom settings are present.
pub(super) fn packed(c: &mut Context<'_>, settings: RootId) -> Outcome {
    super::assert_is_object(c, settings, "settings", "Object")?;
    validate(c, settings)?;
    let settings = if is_undefined(c, settings) {
        c.object_rooted()?
    } else {
        settings
    };
    let entries = entries(c, settings)?;
    if entries
        .iter()
        .any(|&(id, _)| SettingId::from_wire(id).is_none())
    {
        return Ok(c.undefined());
    }
    super::buffer(c, frame::settings_payload(&entries))
}

/// `http2.getUnpackedSettings(buf, options)`.
pub(super) fn unpacked(c: &mut Context<'_>, buffer: RootId, options: RootId) -> Outcome {
    let Some(bytes) = c.view_bytes_rooted(buffer) else {
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                buffer,
                "buf",
                &super::types_expectation("Buffer,TypedArray"),
            )?,
        );
    };
    ensure(bytes.len().is_multiple_of(frame::SETTING_LENGTH), || {
        super::throw(c, Fault::InvalidPackedSettingsLength, &[])
    })?;
    let settings = c.object_rooted()?;
    let mut custom: Option<RootId> = None;
    for (id, value) in frame::settings_entries(&bytes) {
        put_unpacked_entry(c, settings, &mut custom, id, f64::from(value))?;
    }
    if c.is_object_rooted(options)?
        && crate::modules::stream_shared_vm::truthy_member(c, options, "validate")?
    {
        validate(c, settings)?;
    }
    Ok(settings)
}

/// Writes one unpacked SETTINGS entry under the property its identifier has in the object form.
fn put_unpacked_entry(
    c: &mut Context<'_>,
    settings: RootId,
    custom: &mut Option<RootId>,
    id: u16,
    value: f64,
) -> Result<(), RootedError> {
    match SettingId::from_wire(id) {
        Some(SettingId::EnablePush) => put_bool(c, settings, "enablePush", value != 0.0),
        Some(SettingId::EnableConnectProtocol) => {
            put_bool(c, settings, "enableConnectProtocol", value != 0.0)
        }
        Some(SettingId::MaxHeaderListSize) => {
            put_number(c, settings, MAX_HEADER_SIZE, value)?;
            put_number(c, settings, "maxHeaderListSize", value)
        }
        Some(known) => {
            let name = FIELDS
                .iter()
                .find(|(_, field, _)| *field == known)
                .map_or("", |(name, _, _)| name);
            put_number(c, settings, name, value)
        }
        None => put_custom_entry(c, settings, custom, id, value),
    }
}

/// Writes a non-standard entry into the `customSettings` holder, which is created on first use.
fn put_custom_entry(
    c: &mut Context<'_>,
    settings: RootId,
    custom: &mut Option<RootId>,
    id: u16,
    value: f64,
) -> Result<(), RootedError> {
    let holder = match *custom {
        Some(holder) => holder,
        None => {
            let holder = c.object_rooted()?;
            put(c, settings, "customSettings", holder)?;
            *custom = Some(holder);
            holder
        }
    };
    put_number(c, holder, &id.to_string(), value)
}
