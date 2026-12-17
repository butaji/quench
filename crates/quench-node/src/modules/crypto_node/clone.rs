//! Structured cloning of KeyObjects and CryptoKeys.
//!
//! In one realm a clone shares the original's native key. Across runtimes (worker
//! messages) each key travels as a plain record of its encoded material, which the
//! receiving runtime imports again.

use super::keys::{self, Key};
use super::web;
use crate::modules::crypto_asymmetric::{Encoding, Format, KeyKind, OwnedKey};
use crate::modules::crypto_secret_material::Material;
use crate::modules::event_target_shared_vm::{Attrs, Key as PropertyKey};
use crate::modules::host_members::define_data;
use crate::modules::js::{get, put, Context};
use quench_runtime::{RootId, RootedError};
use std::convert::Infallible;
use std::ops::ControlFlow;
use std::sync::Arc;

/// The member that marks a transport record, and what it carries.
const RECORD_MARKER: &str = "__quench_crypto_key_v2__";
const KEY_OBJECT: &str = "KeyObject";
const CRYPTO_KEY: &str = "CryptoKey";

/// A same-realm clone of a KeyObject or CryptoKey; `None` for any other value.
pub(crate) fn clone_key(c: &mut Context<'_>, value: RootId) -> Result<Option<RootId>, RootedError> {
    if let Some(key) = keys::key_object_key(c, value)? {
        return keys::key_object(c, key).map(Some);
    }
    web::clone_crypto_key(c, value)
}

/// `structuredClone` of a value that is or holds a KeyObject or CryptoKey: a key travels as
/// a record of its material, where the generic clone would copy it as an empty ordinary
/// object. Undefined for any other value, and for every value before the module is built.
pub(crate) fn structured_clone(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let value = args.first().copied().unwrap_or(undefined);
    if super::state(c).borrow().modules.crypto.intrinsics.is_none() {
        return Ok(undefined);
    }
    if contains_nested_key(c, value)? {
        let prepared = prepare(c, value)?;
        let cloned = c
            .structured_clone_with_transfers_rooted(prepared, &[])
            .map_err(|error| crate::modules::clone_shared_vm::as_dom_exception(c, error))?;
        return restore(c, cloned);
    }
    Ok(clone_key(c, value)?.unwrap_or(undefined))
}

/// Whether `value` is a KeyObject or CryptoKey.
pub(crate) fn is_key(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    Ok(keys::key_of(c, value)?.is_some())
}

fn encoded(key: &Key) -> Result<(&'static str, Vec<u8>), RootedError> {
    match key {
        Key::Secret(bytes) => Ok(("secret", bytes.to_vec())),
        Key::Asymmetric(owned) => {
            let (name, encoding) = if owned.kind() == KeyKind::Public {
                ("public", Encoding::Spki)
            } else {
                ("private", Encoding::Pkcs8)
            };
            let bytes = owned
                .export(Format::Der, encoding, None, None)
                .map_err(|error| RootedError::host(format!("{error:?}")))?;
            Ok((name, bytes))
        }
    }
}

fn decoded(type_name: &str, bytes: Vec<u8>) -> Result<Key, RootedError> {
    let (kind, encoding) = match type_name {
        "secret" => return Ok(Key::Secret(Material::new(bytes))),
        "public" => (KeyKind::Public, Encoding::Spki),
        _ => (KeyKind::Private, Encoding::Pkcs8),
    };
    let owned = OwnedKey::import(kind, &bytes, Format::Der, Some(encoding), None, None)
        .map_err(|error| RootedError::host(format!("{error:?}")))?;
    Ok(Key::Asymmetric(owned))
}

/// The transport record of a KeyObject or CryptoKey.
fn record(c: &mut Context<'_>, value: RootId) -> Result<Option<RootId>, RootedError> {
    let crypto_key = web::crypto_key_record(c, value)?;
    let Some(key) = keys::key_of(c, value)? else {
        return Ok(None);
    };
    let (type_name, bytes) = encoded(&key)?;
    let record = match crypto_key {
        Some(record) => {
            let kind = c.string_rooted(CRYPTO_KEY);
            put(c, record, RECORD_MARKER, kind)?;
            record
        }
        None => {
            let record = c.null_object_rooted()?;
            let kind = c.string_rooted(KEY_OBJECT);
            put(c, record, RECORD_MARKER, kind)?;
            record
        }
    };
    let type_value = c.string_rooted(type_name);
    put(c, record, "type", type_value)?;
    let data = c.uint8_array_rooted(&bytes)?;
    put(c, record, "data", data)?;
    Ok(Some(record))
}

/// The key a transport record describes.
fn revive(c: &mut Context<'_>, value: RootId) -> Result<Option<RootId>, RootedError> {
    let marker = c.string_rooted(RECORD_MARKER);
    let Some(fields) = c.own_property_fields_rooted(value, marker)? else {
        return Ok(None);
    };
    let kind = match fields.value {
        Some(kind) => c.string_text(kind)?,
        None => None,
    };
    let type_value = get(c, value, "type")?;
    let type_name = c.string_text(type_value)?.unwrap_or_default();
    let data = get(c, value, "data")?;
    let bytes = super::buffer_bytes(c, data).unwrap_or_default();
    let key = Arc::new(decoded(&type_name, bytes)?);
    match kind.as_deref() {
        Some(KEY_OBJECT) => keys::key_object(c, key).map(Some),
        Some(CRYPTO_KEY) => web::crypto_key_from_record(c, key, value).map(Some),
        _ => Ok(None),
    }
}

/// Visits each enumerable own property of `value` in order, reading each value just before its
/// visit, so getters and nested walks interleave as they always have. The first `Break` stops
/// the walk and is returned.
fn for_each_child<B>(
    c: &mut Context<'_>,
    value: RootId,
    mut visit: impl FnMut(&mut Context<'_>, RootId, RootId) -> Result<ControlFlow<B>, RootedError>,
) -> Result<ControlFlow<B>, RootedError> {
    for key in c.enumerable_own_keys_rooted(value, false, true)? {
        let child = c.get_property_rooted(value, key)?;
        if let ControlFlow::Break(stop) = visit(c, key, child)? {
            return Ok(ControlFlow::Break(stop));
        }
    }
    Ok(ControlFlow::Continue(()))
}

/// Whether `value` is a container a payload walk descends into.
fn is_container(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    Ok(c.is_object_rooted(value)?
        && c.clone_metadata_rooted(value)?.is_none()
        && c.builtin_data_rooted(value)?.is_none())
}

/// A payload with its keys replaced by transport records (the payload itself when it
/// holds none).
pub(crate) fn prepare(c: &mut Context<'_>, value: RootId) -> Result<RootId, RootedError> {
    let (copy, found) = replace_keys(c, value, &mut Vec::new())?;
    Ok(if found { copy } else { value })
}

/// `value`'s copy with each key replaced by its record, and whether any key was. `seen` maps
/// each container already copied to its copy and to whether that copy holds a record.
fn replace_keys(
    c: &mut Context<'_>,
    value: RootId,
    seen: &mut Vec<(RootId, RootId, bool)>,
) -> Result<(RootId, bool), RootedError> {
    if !c.is_object_rooted(value)? {
        return Ok((value, false));
    }
    if let Some(record) = record(c, value)? {
        return Ok((record, true));
    }
    if !is_container(c, value)? {
        return Ok((value, false));
    }
    for (old, copy, found) in seen.iter() {
        if c.strict_equal_rooted(*old, value)? {
            return Ok((*copy, *found));
        }
    }
    let copy = if c.is_array_rooted(value)? {
        c.array_rooted(&[])?
    } else {
        c.object_rooted()?
    };
    let index = seen.len();
    seen.push((value, copy, false));
    let mut found = false;
    let mut entries = Vec::new();
    let ControlFlow::Continue(()) = for_each_child::<Infallible>(c, value, |c, key, child| {
        let (child, child_found) = replace_keys(c, child, seen)?;
        found |= child_found;
        entries.push((PropertyKey::Rooted(key), child));
        Ok(ControlFlow::Continue(()))
    })?;
    define_data(c, copy, &entries, Attrs::ENUMERABLE)?;
    seen[index].2 = found;
    Ok((copy, found))
}

/// A received payload with its transport records imported as keys again.
pub(crate) fn restore(c: &mut Context<'_>, value: RootId) -> Result<RootId, RootedError> {
    fn walk(
        c: &mut Context<'_>,
        value: RootId,
        seen: &mut Vec<RootId>,
    ) -> Result<RootId, RootedError> {
        if !c.is_object_rooted(value)? {
            return Ok(value);
        }
        if let Some(key) = revive(c, value)? {
            return Ok(key);
        }
        if !is_container(c, value)? {
            return Ok(value);
        }
        for old in seen.iter() {
            if c.strict_equal_rooted(*old, value)? {
                return Ok(value);
            }
        }
        seen.push(value);
        let ControlFlow::Continue(()) = for_each_child::<Infallible>(c, value, |c, key, child| {
            let revived = walk(c, child, seen)?;
            if !c.strict_equal_rooted(child, revived)? {
                define_data(
                    c,
                    value,
                    &[(PropertyKey::Rooted(key), revived)],
                    Attrs::ENUMERABLE,
                )?;
            }
            Ok(ControlFlow::Continue(()))
        })?;
        Ok(value)
    }
    walk(c, value, &mut Vec::new())
}

/// Whether a payload holds a key below its root.
pub(crate) fn contains_nested_key(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    fn walk(
        c: &mut Context<'_>,
        value: RootId,
        seen: &mut Vec<RootId>,
    ) -> Result<bool, RootedError> {
        if !is_container(c, value)? {
            return Ok(false);
        }
        for old in seen.iter() {
            if c.strict_equal_rooted(*old, value)? {
                return Ok(false);
            }
        }
        seen.push(value);
        let nested = for_each_child(c, value, |c, _, child| {
            let found = is_key(c, child)? || walk(c, child, seen)?;
            Ok(if found {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            })
        })?;
        Ok(nested.is_break())
    }
    if is_key(c, value)? {
        return Ok(false);
    }
    walk(c, value, &mut Vec::new())
}
