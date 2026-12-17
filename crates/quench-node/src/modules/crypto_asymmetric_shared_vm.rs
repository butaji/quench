//! Canonical native PKey ownership. Weak JS handle identities never own JS roots;
//! the actual EVP_PKEY survives through every independently held Arc request.
mod der;
mod ec_pkcs8;
mod errors;
mod jwk;
mod raw;
mod store;

use super::crypto_key_layout::Kind as NativeKind;
pub(crate) use super::crypto_key_material_shared_vm::{
    asymmetric as key, register_asymmetric as register,
};
use super::{
    crypto_asymmetric::{Details, Encoding, Format, KeyError, KeyKind, OwnedKey},
    crypto_secret_material::Material,
};
use crate::modules::codes;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::define_data;
use crate::modules::js::{
    get, Context, FIFTH_ARGUMENT, FOURTH_ARGUMENT, SIXTH_ARGUMENT, THIRD_ARGUMENT,
};
use crate::modules::node_errors_shared_vm::{throw_plain_coded, ErrorClass};
pub(crate) use ec_pkcs8::export_ec_private_pkcs8;
use errors::native_error;
use jwk::import_jwk;
pub(crate) use jwk::{export_jwk, export_owned_jwk};
use quench_runtime::{RootId, RootedError};
use raw::{import_raw, raw_format};
use std::sync::Arc;
use store::import_store_uri;

pub(crate) fn number(c: &mut Context<'_>, value: RootId) -> Result<u32, RootedError> {
    Ok(c.to_number(value)? as u32)
}

fn optional_bytes(c: &mut Context<'_>, value: RootId) -> Option<Material> {
    c.bytes_prefix_rooted(value, usize::MAX).map(Material::new)
}

fn optional_string(c: &mut Context<'_>, value: RootId) -> Result<Option<String>, RootedError> {
    c.string_text(value)
}

/// The native KeyType code of a key kind.
pub(crate) fn native_key_type(kind: KeyKind) -> u32 {
    match kind {
        KeyKind::Public => NativeKind::Public as u32,
        KeyKind::Private => NativeKind::Private as u32,
    }
}

fn encoding(value: u32) -> Option<Encoding> {
    super::crypto_key_layout::Encoding::from_native(value).map(|encoding| encoding.provider())
}

fn serialization_format(value: u32) -> Option<Format> {
    match super::crypto_key_layout::Format::from_native(value)? {
        super::crypto_key_layout::Format::Der => Some(Format::Der),
        super::crypto_key_layout::Format::Pem => Some(Format::Pem),
        _ => None,
    }
}

/// The native key `handle` holds, or the uninitialized-key error.
fn live_key(c: &mut Context<'_>, handle: RootId) -> Result<Arc<OwnedKey>, RootedError> {
    key(c, handle)?.ok_or_else(|| {
        throw_plain_coded(
            c,
            ErrorClass::TypeError,
            codes::CRYPTO_INVALID_KEY_OBJECT_TYPE,
            "Uninitialized asymmetric key",
        )
    })
}

/// Called only after the central KeyObjectHandle receiver and source-side
/// encoding validation. Return type is the actual native KeyType ABI.
pub(crate) fn initialize(
    c: &mut Context<'_>,
    handle: RootId,
    args: &[RootId],
) -> Result<u32, RootedError> {
    let missing = c.undefined();
    let arg = |n: usize| args.get(n).copied().unwrap_or(missing);
    let kind = match NativeKind::from_native(number(c, arg(0))?) {
        Some(NativeKind::Public) => KeyKind::Public,
        Some(NativeKind::Private) => KeyKind::Private,
        _ => {
            return Err(throw_plain_coded(
                c,
                ErrorClass::TypeError,
                codes::INVALID_ARG_VALUE,
                "Invalid asymmetric key type",
            ));
        }
    };
    let owned = import_input(c, kind, args)?;
    register(c, handle, owned)?;
    Ok(native_key_type(kind))
}

/// Positions of the native key-input ABI `[targetType,data,format,type,passphrase,namedCurve]`.
const FORMAT_ARG: usize = THIRD_ARGUMENT;
const TYPE_ARG: usize = FOURTH_ARGUMENT;
const PASSPHRASE_ARG: usize = FIFTH_ARGUMENT;
const NAMED_CURVE_ARG: usize = SIXTH_ARGUMENT;

/// `args` is the native [targetType,data,format,type,passphrase,namedCurve] ABI.
/// Jobs and key consumers borrow this same parser without allocating a JS handle.
pub(crate) fn import_input(
    c: &mut Context<'_>,
    kind: KeyKind,
    args: &[RootId],
) -> Result<Arc<OwnedKey>, RootedError> {
    let missing = c.undefined();
    let arg = |n: usize| args.get(n).copied().unwrap_or(missing);
    if let Some(old) = key(c, arg(1))? {
        return reuse_key(c, kind, old);
    }
    let input_format = number(c, arg(FORMAT_ARG))?;
    if input_format == super::crypto_key_layout::Format::Jwk as u32 {
        return import_jwk(c, arg(1), kind);
    }
    if input_format == super::crypto_key_layout::Format::Store as u32 {
        return import_store_uri(c, kind, arg(1), arg(PASSPHRASE_ARG));
    }
    let bytes = optional_bytes(c, arg(1)).ok_or_else(|| {
        throw_plain_coded(
            c,
            ErrorClass::TypeError,
            codes::INVALID_ARG_TYPE,
            "Key material must be a BufferSource",
        )
    })?;
    match raw_format(input_format) {
        Some(format) => import_raw(c, kind, &bytes, format, arg(TYPE_ARG), arg(NAMED_CURVE_ARG)),
        None => import_encoded(
            c,
            kind,
            &bytes,
            input_format,
            arg(TYPE_ARG),
            arg(PASSPHRASE_ARG),
            arg(NAMED_CURVE_ARG),
        ),
    }
}

/// The native key an existing key object supplies: a public import derives its public half,
/// and a private import takes the private key as it is.
fn reuse_key(
    c: &mut Context<'_>,
    kind: KeyKind,
    old: Arc<OwnedKey>,
) -> Result<Arc<OwnedKey>, RootedError> {
    match (kind, old.kind()) {
        (KeyKind::Public, _) => Ok(Arc::new(old.to_public().map_err(|e| native_error(c, e))?)),
        (KeyKind::Private, KeyKind::Private) => Ok(old),
        _ => Err(throw_plain_coded(
            c,
            ErrorClass::TypeError,
            codes::CRYPTO_INVALID_KEY_OBJECT_TYPE,
            "Invalid key object type public, expected private.",
        )),
    }
}

/// A key in one of the serialized encodings the native `format` code names, with its
/// encoding, passphrase and curve taken from the given values.
fn import_encoded(
    c: &mut Context<'_>,
    kind: KeyKind,
    bytes: &[u8],
    format: u32,
    encoding_value: RootId,
    passphrase: RootId,
    named_curve: RootId,
) -> Result<Arc<OwnedKey>, RootedError> {
    let format = serialization_format(format).ok_or_else(|| {
        throw_plain_coded(
            c,
            ErrorClass::TypeError,
            codes::INVALID_ARG_VALUE,
            "Unsupported key format",
        )
    })?;
    let enc = if c
        .rooted_value(encoding_value)
        .is_some_and(|v| v.is_undefined())
    {
        None
    } else {
        encoding(number(c, encoding_value)?)
    };
    let passphrase = optional_bytes(c, passphrase);
    let named_curve = optional_string(c, named_curve)?;
    let owned = OwnedKey::import(
        kind,
        bytes,
        format,
        enc,
        passphrase.as_deref(),
        named_curve.as_deref(),
    )
    .map_err(|e| native_error(c, e))?;
    Ok(Arc::new(owned))
}

pub(crate) fn export(
    c: &mut Context<'_>,
    handle: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let key = live_key(c, handle)?;
    let missing = c.undefined();
    let arg = |n: usize| args.get(n).copied().unwrap_or(missing);
    let format = serialization_format(number(c, arg(0))?).ok_or_else(|| {
        throw_plain_coded(
            c,
            ErrorClass::TypeError,
            codes::INVALID_ARG_VALUE,
            "Unsupported key format",
        )
    })?;
    let enc = encoding(number(c, arg(1))?).ok_or_else(|| {
        throw_plain_coded(
            c,
            ErrorClass::TypeError,
            codes::INVALID_ARG_VALUE,
            "Unsupported key encoding",
        )
    })?;
    let cipher = optional_string(c, arg(THIRD_ARGUMENT))?;
    let passphrase = optional_bytes(c, arg(FOURTH_ARGUMENT));
    let bytes = Material::new(
        key.export(format, enc, cipher.as_deref(), passphrase.as_deref())
            .map_err(|e| native_error(c, e))?,
    );
    if format == Format::Pem {
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| RootedError::host("Native PEM is not UTF-8"))?;
        Ok(c.string_rooted(text))
    } else {
        super::buffer_shared_vm::from_bytes(c, &bytes)
    }
}

pub(crate) fn key_detail(
    c: &mut Context<'_>,
    handle: RootId,
    target: RootId,
) -> Result<RootId, RootedError> {
    let key = live_key(c, handle)?;
    if !matches!(
        key.key_type(),
        Some("rsa" | "rsa-pss" | "dsa" | "ec" | "dh")
    ) {
        return Err(throw_plain_coded(
            c,
            ErrorClass::RangeError,
            codes::CRYPTO_INVALID_KEYTYPE,
            "Invalid key type",
        ));
    }
    define_key_details(c, target, &key)?;
    Ok(target)
}

/// The sizes, curve, digests and salt length a key reports, defined on `target` in Node's
/// order.
fn define_key_details(
    c: &mut Context<'_>,
    target: RootId,
    key: &OwnedKey,
) -> Result<(), RootedError> {
    let details = key.details().map_err(|e| native_error(c, e))?;
    define_key_sizes(c, target, &details)?;
    define_key_names(c, target, &details)
}

/// The modulus and divisor lengths and the public exponent a key reports.
fn define_key_sizes(
    c: &mut Context<'_>,
    target: RootId,
    details: &Details,
) -> Result<(), RootedError> {
    for (name, value) in [
        ("modulusLength", details.modulus_length),
        ("divisorLength", details.divisor_length),
    ] {
        if let Some(value) = value {
            let value = c.number(f64::from(value));
            let member_key = c.string_rooted(name);
            define_data(
                c,
                target,
                &[(Key::Rooted(member_key), value)],
                Attrs::ENUMERABLE,
            )?;
        }
    }
    if let Some(bytes) = &details.public_exponent {
        let value = super::crypto_secret_job_shared_vm::encode_bytes(c, bytes)?;
        define_data(
            c,
            target,
            &[(Key::Name("publicExponent"), value)],
            Attrs::ENUMERABLE,
        )?
    }
    Ok(())
}

/// The curve, digest names and salt length a key reports.
fn define_key_names(
    c: &mut Context<'_>,
    target: RootId,
    details: &Details,
) -> Result<(), RootedError> {
    for (name, value) in [
        ("namedCurve", &details.named_curve),
        ("hashAlgorithm", &details.hash_algorithm),
        ("mgf1HashAlgorithm", &details.mgf1_hash_algorithm),
    ] {
        if let Some(value) = value {
            let value = c.string_rooted(value);
            let member_key = c.string_rooted(name);
            define_data(
                c,
                target,
                &[(Key::Rooted(member_key), value)],
                Attrs::ENUMERABLE,
            )?;
        }
    }
    if let Some(value) = details.salt_length {
        let value = c.number(f64::from(value));
        define_data(
            c,
            target,
            &[(Key::Name("saltLength"), value)],
            Attrs::ENUMERABLE,
        )?
    }
    Ok(())
}

pub(crate) fn key_type(c: &mut Context<'_>, handle: RootId) -> Result<RootId, RootedError> {
    let key = live_key(c, handle)?;
    Ok(match key.key_type_name() {
        Some(value) => c.string_rooted(&value),
        None => c.undefined(),
    })
}

pub(crate) fn raw(
    c: &mut Context<'_>,
    handle: RootId,
    private: bool,
    compressed: bool,
) -> Result<RootId, RootedError> {
    let key = live_key(c, handle)?;
    if matches!(key.key_type(), Some("rsa" | "rsa-pss" | "dsa" | "dh")) {
        return Err(throw_plain_coded(
            c,
            ErrorClass::Error,
            codes::CRYPTO_INCOMPATIBLE_KEY_OPTIONS,
            "The selected key encoding is incompatible with the key type",
        ));
    }
    let bytes = Material::new(
        if private {
            key.raw_private()
        } else {
            key.raw_public(compressed)
        }
        .map_err(|e| native_error(c, e))?,
    );
    super::buffer_shared_vm::from_bytes(c, &bytes)
}

pub(crate) fn raw_seed(c: &mut Context<'_>, handle: RootId) -> Result<RootId, RootedError> {
    let key = live_key(c, handle)?;
    if !key
        .key_type_name()
        .is_some_and(|name| name.starts_with("ml-dsa-") || name.starts_with("ml-kem-"))
    {
        return Err(throw_plain_coded(
            c,
            ErrorClass::Error,
            codes::CRYPTO_INCOMPATIBLE_KEY_OPTIONS,
            "The selected key encoding is incompatible with the key type",
        ));
    }
    let bytes = Material::new(key.raw_private().map_err(|e| native_error(c, e))?);
    super::buffer_shared_vm::from_bytes(c, &bytes)
}
