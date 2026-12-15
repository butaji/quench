//! Native key slot ownership for the configured Node key classes.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::crypto_secret_material::Material;
use crate::modules::js::{Context, get, node_state};
use quench_runtime::{RootId, RootedError};
use std::sync::Arc;

#[path = "crypto_key_shared_vm/dispatch.rs"]
mod dispatch;
#[path = "crypto_key_shared_vm/stored.rs"]
mod stored;
pub(crate) use dispatch::operation;
// Node crypto_keys.cc's native key type and slot tuple ABI.
const KEY_TYPE_SECRET: f64 = super::crypto_key_layout::Kind::Secret as u32 as f64;
const KEY_TYPE_PUBLIC: f64 = super::crypto_key_layout::Kind::Public as u32 as f64;
const KEY_TYPE_PRIVATE: f64 = super::crypto_key_layout::Kind::Private as u32 as f64;
const KEY_SLOT_COUNT: usize = 2;
const CRYPTO_KEY_SLOT_COUNT: usize = 7;
const CACHE: &str = "\0builtin:crypto/native-key-slots";
fn fail(c: &mut Context<'_>, message: &str) -> RootedError {
    match c.type_error_rooted(message) {
        Ok(e) => c.throw(e),
        Err(e) => e,
    }
}
// NativeKeyObject::GetSlots and NativeCryptoKey::GetSlots reject unbranded
// receivers before the source classes access their private lazy caches.
fn function(
    c: &mut Context<'_>,
    state: RootId,
    op: &str,
    constructor: bool,
) -> Result<RootId, RootedError> {
    let display = match op {
        "handle" | "keyBase" | "cryptoBase" => "",
        "keyClass" => "createNativeKeyObjectClass",
        "cryptoClass" => "createCryptoKeyClass",
        "isKey" => "isKeyObject",
        "keySlots" => "getKeyObjectSlots",
        "cryptoSlots" => "getCryptoKeySlots",
        _ => op,
    };
    let operation = c.string_rooted(op);
    let data = c.array_rooted(&[state, operation])?;
    let function = if constructor {
        c.host_constructor_with_data(crate::host::shared_vm::operation!("cryptoKeySlots"), data)?
    } else {
        c.host_function_with_data(crate::host::shared_vm::operation!("cryptoKeySlots"), data)?
    };
    let key = c.string_rooted("name");
    let display = c.string_rooted(display);
    install_members(
        c,
        function,
        &[
            Member::Data(Key::Rooted(key), DataValue::Capture(0)),
        ],
        Attrs::CONFIGURABLE,
        &[display],
    )?;
    if matches!(op, "getKeyObjectHandle" | "getKeyObjectType") {
        let key = c.string_rooted("length");
        let length = c.number(1.0);
        install_members(
            c,
            function,
            &[
                Member::Data(Key::Rooted(key), DataValue::Capture(0)),
            ],
            Attrs::CONFIGURABLE,
            &[length],
        )?;
    }
    Ok(function)
}

fn state(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    if let Some(value) = node_state(c)
        .borrow()
        .apis
        .builtin_cache
        .get(CACHE)
        .copied()
    {
        return Ok(value);
    }
    let state = c.null_object_rooted()?;
    let global = c.global_root()?;
    let wm = match c.startup_data_property_rooted(global, "WeakMap") {
        Some(value) => value,
        None => get(c, global, "WeakMap")?,
    };
    for name in ["handles", "keys", "cryptoKeys"] {
        let map = c.construct_rooted(wm, wm, &[])?;
        {
            let member_key = c.string_rooted(name);
            install_members(c, state, &[Member::Data(Key::Rooted(member_key), DataValue::Capture(0))], Attrs::ENUMERABLE, &[map])?;
        }
    }
    let map = get(c, state, "handles")?;
    let prototype = c.prototype_rooted(map)?;
    let setter = match c.startup_data_property_rooted(prototype, "set") {
        Some(value) => value,
        None => get(c, map, "set")?,
    };
    install_members(
        c,
        state,
        &[
            Member::Data(Key::Name("set"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[setter],
    )?;
    let root = c.retain(state)?;
    node_state(c)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(CACHE.into(), root);
    Ok(state)
}
fn store(
    c: &mut Context<'_>,
    state: RootId,
    map: &str,
    key: RootId,
    value: RootId,
) -> Result<(), RootedError> {
    let map = get(c, state, map)?;
    let setter = get(c, state, "set")?;
    c.call_rooted(setter, map, &[key, value])?;
    Ok(())
}
fn lookup(
    c: &mut Context<'_>,
    state: RootId,
    map: &str,
    key: RootId,
) -> Result<RootId, RootedError> {
    let map = get(c, state, map)?;
    c.weak_map_get_rooted(map, key)
}

fn key_slots(c: &mut Context<'_>, state: RootId, key: RootId) -> Result<RootId, RootedError> {
    let existing = lookup(c, state, "keys", key)?;
    if c.is_object_rooted(existing)? {
        return Ok(existing);
    }
    for (name, secret) in [("secretBrands", true), ("asymmetricBrands", false)] {
        let map = get(c, state, name)?;
        if !c.is_object_rooted(map)? {
            continue;
        }
        let data = c.weak_map_get_rooted(map, key)?;
        if !c.is_object_rooted(data)? {
            continue;
        }
        return new_slots(c, state, key, secret, data);
    }
    Ok(c.undefined())
}

fn new_slots(
    c: &mut Context<'_>,
    state: RootId,
    key: RootId,
    secret: bool,
    data: RootId,
) -> Result<RootId, RootedError> {
    let (kind, bytes) = key_kind_and_bytes(c, secret, data)?;
    let constructor = super::buffer_shared_vm::fast_buffer_constructor(c)?;
    let bytes = c.construct_rooted(constructor, constructor, &[bytes])?;
    let handle = new_handle(c, state)?;
    let record = lookup(c, state, "handles", handle)?;
    let kind = c.number(kind);
    install_members(
        c,
        record,
        &[
            Member::Data(Key::Name("type"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[kind],
    )?;
    if secret {
        register_slot_secret(c, handle, bytes)?;
    } else {
        install_members(
            c,
            record,
            &[
                Member::Data(Key::Name("bytes"), DataValue::Capture(0)),
            ],
            Attrs::ENUMERABLE,
            &[bytes],
        )?;
    }
    let slots = c.array_rooted(&[kind, handle])?;
    store(c, state, "keys", key, slots)?;
    Ok(slots)
}

fn key_kind_and_bytes(
    c: &mut Context<'_>,
    secret: bool,
    data: RootId,
) -> Result<(f64, RootId), RootedError> {
    if secret {
        return Ok((KEY_TYPE_SECRET, data));
    }
    let kind = get(c, data, "type")?;
    let kind = c.to_string(kind)?;
    let kind = if kind == "public" {
        KEY_TYPE_PUBLIC
    } else {
        KEY_TYPE_PRIVATE
    };
    Ok((kind, get(c, data, "der")?))
}

fn register_slot_secret(
    c: &mut Context<'_>,
    handle: RootId,
    bytes: RootId,
) -> Result<(), RootedError> {
    let bytes = c
        .bytes_prefix_rooted(bytes, usize::MAX)
        .ok_or_else(|| fail(c, "Legacy secret bytes are unavailable"))?;
    super::crypto_key_material_shared_vm::register_secret(c, handle, Arc::new(Material::new(bytes)))
}

fn new_handle(c: &mut Context<'_>, state: RootId) -> Result<RootId, RootedError> {
    let handle_ctor = get(c, state, "handleConstructor")?;
    let handle_ctor = if c.is_callable_rooted(handle_ctor)? {
        handle_ctor
    } else {
        binding(c)?;
        get(c, state, "handleConstructor")?
    };
    c.construct_rooted(handle_ctor, handle_ctor, &[])
}

pub(crate) fn binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let state = state(c)?;
    let cached = get(c, state, "binding")?;
    if c.is_object_rooted(cached)? {
        return Ok(cached);
    }
    let module = c.object_rooted()?;
    for (name, op, ctor) in [
        ("KeyObjectHandle", "handle", true),
        ("createNativeKeyObjectClass", "keyClass", false),
        ("createCryptoKeyClass", "cryptoClass", false),
        ("isKeyObject", "isKey", false),
        ("isCryptoKey", "isCryptoKey", false),
        ("getKeyObjectSlots", "keySlots", false),
        ("getCryptoKeySlots", "cryptoSlots", false),
    ] {
        let f = function(c, state, op, ctor)?;
        {
            let member_key = c.string_rooted(name);
            install_members(c, module, &[Member::Data(Key::Rooted(member_key), DataValue::Capture(0))], Attrs::ENUMERABLE, &[f])?;
        }
        if name == "KeyObjectHandle" {
            define_handle_methods(c, state, f)?;
        }
    }
    for &(name, n) in super::crypto_key_layout::CONSTANTS {
        let value = c.number(f64::from(n));
        {
            let member_key = c.string_rooted(name);
            install_members(c, module, &[Member::Data(Key::Rooted(member_key), DataValue::Capture(0))], Attrs::ENUMERABLE, &[value])?;
        }
    }
    install_members(
        c,
        state,
        &[
            Member::Data(Key::Name("binding"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[module],
    )?;
    Ok(module)
}

fn define_handle_methods(
    c: &mut Context<'_>,
    state: RootId,
    handle: RootId,
) -> Result<(), RootedError> {
    install_members(
        c,
        state,
        &[
            Member::Data(Key::Name("handleConstructor"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[handle],
    )?;
    let proto = get(c, handle, "prototype")?;
    for name in [
        "init",
        "export",
        "equals",
        "getKeyType",
        "getSymmetricKeySize",
        "getAsymmetricKeyType",
        "keyDetail",
        "exportJwk",
        "rawPublicKey",
        "rawPrivateKey",
        "rawSeed",
        "exportECPublicRaw",
        "exportECPrivateRaw",
        "exportECPrivatePkcs8",
        "checkEcKeyData",
    ] {
        let method = function(c, state, name, false)?;
        {
            let member_key = c.string_rooted(name);
            install_members(c, proto, &[Member::Data(Key::Rooted(member_key), DataValue::Capture(0))], Attrs::ENUMERABLE, &[method])?;
        }
    }
    Ok(())
}
/// Build actual generated-key handles using the same secret ownership/slot path.
/// No new brand map, global key IDs, or duplicated key material representation.
pub(crate) fn generated_secret(
    c: &mut Context<'_>,
    bytes: Material,
    crypto: Option<(RootId, RootId, RootId)>,
) -> Result<RootId, RootedError> {
    let binding = binding(c)?;
    let constructor = get(c, binding, "KeyObjectHandle")?;
    let handle = c.construct_rooted(constructor, constructor, &[])?;
    let state = state(c)?;
    let record = lookup(c, state, "handles", handle)?;
    super::crypto_key_material_shared_vm::register_secret(c, handle, Arc::new(bytes))?;
    let kind = c.number(KEY_TYPE_SECRET);
    install_members(
        c,
        record,
        &[
            Member::Data(Key::Name("type"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[kind],
    )?;
    if let Some((algorithm, usages, extractable)) = crypto {
        let constructor = get(c, state, "internalCryptoKeyConstructor")?;
        if !c.is_callable_rooted(constructor)? {
            return Err(RootedError::host("SDK InternalCryptoKey not initialized"));
        }
        c.construct_rooted(
            constructor,
            constructor,
            &[handle, algorithm, usages, extractable],
        )
    } else {
        Ok(handle)
    }
}

/// A native Hmac/HKDF retains the same immutable native secret owner. Guest
/// fields and mutable public constructors cannot grant key access.
#[cfg(quench_openssl_provider)]
pub(crate) fn secret_bytes(
    c: &mut Context<'_>,
    value: RootId,
) -> Result<Arc<Material>, RootedError> {
    if let Some(secret) = super::crypto_key_material_shared_vm::secret(c, value)? {
        return Ok(secret);
    }
    if let Some(bytes) = c.bytes_prefix_rooted(value, usize::MAX) {
        return Ok(Arc::new(Material::new(bytes)));
    }
    Err(fail(c, "Invalid native secret key handle"))
}
/// Actual asymmetric handles use the same source-owned KeyObject slot authority.
#[cfg(quench_openssl_provider)]
pub(crate) fn generated_asymmetric(
    c: &mut Context<'_>,
    key: std::sync::Arc<super::crypto_asymmetric::OwnedKey>,
    crypto: Option<(RootId, RootId, RootId)>,
) -> Result<RootId, RootedError> {
    let binding = binding(c)?;
    let constructor = get(c, binding, "KeyObjectHandle")?;
    let handle = c.construct_rooted(constructor, constructor, &[])?;
    let state = state(c)?;
    let record = lookup(c, state, "handles", handle)?;
    let kind = c.number(
        if key.kind() == super::crypto_asymmetric::KeyKind::Private {
            KEY_TYPE_PRIVATE
        } else {
            KEY_TYPE_PUBLIC
        },
    );
    install_members(
        c,
        record,
        &[
            Member::Data(Key::Name("type"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[kind],
    )?;
    super::crypto_asymmetric_shared_vm::register(c, handle, key)?;
    if let Some((algorithm, usages, extractable)) = crypto {
        let constructor = get(c, state, "internalCryptoKeyConstructor")?;
        if !c.is_callable_rooted(constructor)? {
            return Err(RootedError::host("SDK InternalCryptoKey not initialized"));
        }
        c.construct_rooted(
            constructor,
            constructor,
            &[handle, algorithm, usages, extractable],
        )
    } else {
        Ok(handle)
    }
}
