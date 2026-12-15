//! Native key operations: the source classes' calls into their key slots, routed by operation name.
use super::stored::stored_key_method;
use super::*;
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

/// The index of `KeyObjectHandle.init`'s format argument.
const INIT_FORMAT_ARGUMENT: usize = 2;
/// The format value of a JWK import.
const JWK_FORMAT: f64 = super::super::crypto_key_layout::Format::Jwk as u32 as f64;
/// The compressed-point format value of `exportECPublicRaw`.
#[cfg(quench_openssl_provider)]
const COMPRESSED_POINT_FORMAT: f64 = 2.0;
/// The argument indices before the receiver in a CryptoKey's native slot tuple.
const CRYPTO_SLOT_ARGS_BEFORE: [usize; 3] = [3, 1, 2];
/// The argument indices after the receiver in a CryptoKey's native slot tuple.
const CRYPTO_SLOT_ARGS_AFTER: [usize; 2] = [4, 5];

/// One operation's receiver, arguments and first argument (`undefined` when absent).
pub(super) struct Call<'a> {
    pub(super) state: RootId,
    pub(super) receiver: RootId,
    pub(super) args: &'a [RootId],
    pub(super) arg: RootId,
    pub(super) missing: RootId,
}

pub(crate) fn operation(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let state = get(c, data, "0")?;
    let op = get(c, data, "1")?;
    let op = c.to_string(op)?;
    let missing = c.undefined();
    let arg = args.first().copied().unwrap_or(missing);
    let call = Call {
        state,
        receiver,
        args,
        arg,
        missing,
    };
    match op.as_str() {
        "keyClass" | "cryptoClass" => class_constructor(c, &call, &op),
        "handle" => new_handle(c, &call),
        "init" => init_handle(c, &call),
        "keyBase" | "cryptoBase" => base_slots(c, &call, &op),
        "getKeyObjectHandle" | "getKeyObjectType" => key_object_field(c, &call, &op),
        "isKey" => is_key(c, &call),
        "isCryptoKey" | "keySlots" | "cryptoSlots" => slot_tuple(c, &call, &op),
        _ => handle_method(c, &call, &op),
    }
}

/// The argument at `index`, or `undefined` when the call passed fewer.
fn argument(call: &Call<'_>, index: usize) -> RootId {
    call.args.get(index).copied().unwrap_or(call.missing)
}

fn unknown_operation() -> RootedError {
    RootedError::host("Unknown native key operation")
}

fn class_constructor(
    c: &mut Context<'_>,
    call: &Call<'_>,
    op: &str,
) -> Result<RootId, RootedError> {
    let base_name = if op == "keyClass" {
        "keyBase"
    } else {
        "cryptoBase"
    };
    let base = function(c, call.state, base_name, true)?;
    let classes = c.call_rooted(call.arg, call.missing, &[base])?;
    if op == "keyClass" {
        install_members(
            c,
            call.state,
            &[Member::Data(
                Key::Name("keyObjectClasses"),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[classes],
        )?;
    } else {
        let internal = get(c, classes, "1")?;
        install_members(
            c,
            call.state,
            &[Member::Data(
                Key::Name("internalCryptoKeyConstructor"),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[internal],
        )?;
    }
    Ok(classes)
}

fn new_handle(c: &mut Context<'_>, call: &Call<'_>) -> Result<RootId, RootedError> {
    let value = c.null_object_rooted()?;
    store(c, call.state, "handles", call.receiver, value)?;
    Ok(call.receiver)
}

fn init_handle(c: &mut Context<'_>, call: &Call<'_>) -> Result<RootId, RootedError> {
    let value = lookup(c, call.state, "handles", call.receiver)?;
    if !c.is_object_rooted(value)? {
        return Err(fail(c, "Invalid key handle"));
    }
    let kind = c.to_number(call.arg)?;
    if kind != KEY_TYPE_SECRET {
        return init_non_secret(c, call, value);
    }
    let bytes = call.args.get(1).copied().unwrap_or(call.missing);
    let format = argument(call, INIT_FORMAT_ARGUMENT);
    let bytes = if c.to_number(format)? == JWK_FORMAT {
        jwk_octet_bytes(c, bytes)?
    } else {
        c.bytes_prefix_rooted(bytes, usize::MAX)
            .ok_or_else(|| fail(c, "Key material must be a byte view"))?
    };
    super::super::crypto_key_material_shared_vm::register_secret(
        c,
        call.receiver,
        Arc::new(Material::new(bytes)),
    )?;
    install_members(
        c,
        value,
        &[Member::Data(Key::Name("type"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[call.arg],
    )?;
    Ok(c.undefined())
}

/// A validated JWK's octet key. WebCrypto's AES/HMAC imports pass the JWK to init(), whose `k`
/// is decoded as Node's native KeyObjectHandle does, not treated as a BufferSource.
fn jwk_octet_bytes(c: &mut Context<'_>, jwk: RootId) -> Result<Vec<u8>, RootedError> {
    let kty = get(c, jwk, "kty")?;
    if c.to_string(kty)? != "oct" {
        return Err(fail(c, "Invalid JWK key type"));
    }
    let encoded = get(c, jwk, "k")?;
    let encoded = c.to_string(encoded)?;
    Ok(super::super::buffer_codec::base64_decode(
        encoded.as_bytes(),
    ))
}

#[cfg(quench_openssl_provider)]
fn init_non_secret(
    c: &mut Context<'_>,
    call: &Call<'_>,
    value: RootId,
) -> Result<RootId, RootedError> {
    let kind = super::super::crypto_asymmetric_shared_vm::initialize(c, call.receiver, call.args)?;
    let kind = c.number(f64::from(kind));
    install_members(
        c,
        value,
        &[Member::Data(Key::Name("type"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[kind],
    )?;
    let format = argument(call, INIT_FORMAT_ARGUMENT);
    if c.to_number(format)? == JWK_FORMAT {
        Ok(kind)
    } else {
        Ok(c.undefined())
    }
}

#[cfg(not(quench_openssl_provider))]
fn init_non_secret(
    c: &mut Context<'_>,
    call: &Call<'_>,
    value: RootId,
) -> Result<RootId, RootedError> {
    let bytes = call.args.get(1).copied().unwrap_or(call.missing);
    let bytes = c
        .bytes_prefix_rooted(bytes, usize::MAX)
        .ok_or_else(|| fail(c, "Key material must be a byte view"))?;
    let bytes = c.uint8_array_rooted(&bytes)?;
    install_members(
        c,
        value,
        &[Member::Data(Key::Name("bytes"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[bytes],
    )?;
    install_members(
        c,
        value,
        &[Member::Data(Key::Name("type"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[call.arg],
    )?;
    Ok(c.boolean(true))
}

fn base_slots(c: &mut Context<'_>, call: &Call<'_>, op: &str) -> Result<RootId, RootedError> {
    let handle = lookup(c, call.state, "handles", call.arg)?;
    if !c.is_object_rooted(handle)? {
        return Err(fail(c, "Invalid key handle"));
    }
    let kind = get(c, handle, "type")?;
    if c.rooted_value(kind).is_some_and(|v| v.is_undefined()) {
        return Err(fail(c, "Uninitialized key handle"));
    }
    let slots = if op == "keyBase" {
        c.array_rooted(&[kind, call.arg])?
    } else {
        let [a3, a1, a2] = CRYPTO_SLOT_ARGS_BEFORE.map(|index| argument(call, index));
        let [a4, a5] = CRYPTO_SLOT_ARGS_AFTER.map(|index| argument(call, index));
        c.array_rooted(&[kind, a3, a1, a2, call.arg, a4, a5])?
    };
    let map = if op == "keyBase" {
        "keys"
    } else {
        "cryptoKeys"
    };
    store(c, call.state, map, call.receiver, slots)?;
    if op == "keyBase" {
        share_secret_brand(c, call, kind)?;
    }
    Ok(call.receiver)
}

/// Source-created secrets and the existing cipher/KDF provider share this exact native byte
/// owner. No second material copy or key ID.
fn share_secret_brand(
    c: &mut Context<'_>,
    call: &Call<'_>,
    kind: RootId,
) -> Result<(), RootedError> {
    let secret = c.rooted_value(kind).and_then(|value| value.as_number()) == Some(KEY_TYPE_SECRET);
    if !secret {
        return Ok(());
    }
    let brands = get(c, call.state, "secretBrands")?;
    if c.is_object_rooted(brands)? {
        let setter = get(c, call.state, "set")?;
        c.call_rooted(setter, brands, &[call.receiver, call.arg])?;
    }
    Ok(())
}

fn key_object_field(c: &mut Context<'_>, call: &Call<'_>, op: &str) -> Result<RootId, RootedError> {
    let slots = key_slots(c, call.state, call.arg)?;
    if !c.is_object_rooted(slots)? {
        return Err(fail(c, "Invalid key receiver"));
    }
    if op == "getKeyObjectHandle" {
        return get(c, slots, "1");
    }
    let kind = get(c, slots, "0")?;
    let kind = c.to_number(kind)?;
    Ok(c.string_rooted(if kind == KEY_TYPE_SECRET {
        "secret"
    } else if kind == KEY_TYPE_PUBLIC {
        "public"
    } else {
        "private"
    }))
}

fn is_key(c: &mut Context<'_>, call: &Call<'_>) -> Result<RootId, RootedError> {
    for name in ["keys", "secretBrands", "asymmetricBrands"] {
        let map = get(c, call.state, name)?;
        if !c.is_object_rooted(map)? {
            continue;
        }
        let value = c.weak_map_get_rooted(map, call.arg)?;
        if c.is_object_rooted(value)? {
            return Ok(c.boolean(true));
        }
    }
    Ok(c.boolean(false))
}

fn slot_tuple(c: &mut Context<'_>, call: &Call<'_>, op: &str) -> Result<RootId, RootedError> {
    let slots = if op == "keySlots" {
        key_slots(c, call.state, call.arg)?
    } else {
        lookup(c, call.state, "cryptoKeys", call.arg)?
    };
    if op.starts_with("is") {
        return Ok(c.boolean(c.rooted_value(slots).is_some_and(|v| !v.is_undefined())));
    }
    if !c.is_object_rooted(slots)? {
        return Err(invalid_this(c, op));
    }
    // Source owns its lazy cache tuple; it must not mutate native slots.
    slot_values(c, slots, op)
}

fn slot_values(c: &mut Context<'_>, slots: RootId, op: &str) -> Result<RootId, RootedError> {
    let count = if op == "keySlots" {
        KEY_SLOT_COUNT
    } else {
        CRYPTO_KEY_SLOT_COUNT
    };
    let mut values = Vec::with_capacity(count);
    for index in 0..count {
        values.push(get(c, slots, &index.to_string())?);
    }
    c.array_rooted(&values)
}

fn invalid_this(c: &mut Context<'_>, op: &str) -> RootedError {
    let kind = if op == "keySlots" {
        "KeyObject"
    } else {
        "CryptoKey"
    };
    let message = format!("Value of \"this\" must be of type {kind}");
    throw_plain_coded(
        c,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_THIS,
        &message,
    )
}

fn handle_method(c: &mut Context<'_>, call: &Call<'_>, op: &str) -> Result<RootId, RootedError> {
    match op {
        "getKeyType" | "getSymmetricKeySize" | "export" | "equals" => {
            stored_key_method(c, call, op)
        }
        _ => asymmetric_method(c, call, op),
    }
}

#[cfg(quench_openssl_provider)]
fn asymmetric_method(
    c: &mut Context<'_>,
    call: &Call<'_>,
    op: &str,
) -> Result<RootId, RootedError> {
    match op {
        "getAsymmetricKeyType" => {
            super::super::crypto_asymmetric_shared_vm::key_type(c, call.receiver)
        }
        "keyDetail" => {
            super::super::crypto_asymmetric_shared_vm::key_detail(c, call.receiver, call.arg)
        }
        "exportJwk" => jwk_export(c, call),
        "rawPublicKey" | "exportECPublicRaw" => raw_public_key(c, call, op),
        _ => asymmetric_encoding(c, call, op),
    }
}

#[cfg(quench_openssl_provider)]
fn jwk_export(c: &mut Context<'_>, call: &Call<'_>) -> Result<RootId, RootedError> {
    let allow = call.args.get(1).copied().unwrap_or(call.missing);
    let allow = c.truthy_rooted(allow)?;
    if super::super::crypto_asymmetric_shared_vm::key(c, call.receiver)?.is_some() {
        return super::super::crypto_asymmetric_shared_vm::export_jwk(
            c,
            call.receiver,
            call.arg,
            allow,
        );
    }
    let bytes = secret_bytes(c, call.receiver)?;
    let kty = c.string_rooted("oct");
    install_members(
        c,
        call.arg,
        &[Member::Data(Key::Name("kty"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[kty],
    )?;
    let mut text = super::super::buffer_codec::base64_encode(&bytes, false, true);
    let encoded = c.string_rooted(&text);
    super::super::crypto_secret_material::cleanse(unsafe { text.as_bytes_mut() });
    install_members(
        c,
        call.arg,
        &[Member::Data(Key::Name("k"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[encoded],
    )?;
    Ok(call.arg)
}

#[cfg(quench_openssl_provider)]
fn raw_public_key(c: &mut Context<'_>, call: &Call<'_>, op: &str) -> Result<RootId, RootedError> {
    let compressed = op == "exportECPublicRaw" && c.to_number(call.arg)? == COMPRESSED_POINT_FORMAT;
    super::super::crypto_asymmetric_shared_vm::raw(c, call.receiver, false, compressed)
}

#[cfg(quench_openssl_provider)]
fn asymmetric_encoding(
    c: &mut Context<'_>,
    call: &Call<'_>,
    op: &str,
) -> Result<RootId, RootedError> {
    match op {
        "rawPrivateKey" | "exportECPrivateRaw" => {
            super::super::crypto_asymmetric_shared_vm::raw(c, call.receiver, true, false)
        }
        "rawSeed" => super::super::crypto_asymmetric_shared_vm::raw_seed(c, call.receiver),
        "exportECPrivatePkcs8" => {
            super::super::crypto_asymmetric_shared_vm::export_ec_private_pkcs8(c, call.receiver)
        }
        "checkEcKeyData" => {
            let key = super::super::crypto_asymmetric_shared_vm::key(c, call.receiver)?;
            Ok(c.boolean(key.is_some_and(|key| key.check_ec_key_data())))
        }
        _ => Err(unknown_operation()),
    }
}

#[cfg(not(quench_openssl_provider))]
fn asymmetric_method(_: &mut Context<'_>, _: &Call<'_>, _: &str) -> Result<RootId, RootedError> {
    Err(unknown_operation())
}
