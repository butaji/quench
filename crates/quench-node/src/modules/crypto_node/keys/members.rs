//! The KeyObject and key-class members: getters, `equals`, `export`, `toCryptoKey`.

use super::encoding::{encode_key, parse_key_encoding};
use super::input::key_error;
use super::jwk::export_jwk;
use super::{key_object_key, this_key, Key};
use crate::modules::crypto_asymmetric::{KeyKind, OwnedKey};
use crate::modules::crypto_node::errors::CryptoError;
use crate::modules::crypto_node::{buffer, errors, object_argument, web};
use crate::modules::js::{arg, get, is_undefined, put, Context, Outcome, THIRD_ARGUMENT};
use crate::modules::node_errors_shared_vm::ensure;
use quench_runtime::{RootId, RootedError};

/// `new KeyObject(type, handle)`: Node's validation; handles are never exposed.
pub(crate) fn constructor(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (type_value, handle) = (arg(c, args, 0), arg(c, args, 1));
    let known = matches!(
        c.string_text(type_value)?.as_deref(),
        Some("secret" | "public" | "private")
    );
    ensure(known, || {
        errors::invalid_value(c, type_value, "type", "is invalid")
    })?;
    Err(errors::invalid_type(c, handle, "handle", "of type object"))
}

/// `keyObject.type`.
pub(crate) fn get_type(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let key = this_key(c, this)?;
    Ok(c.string_rooted(key.type_name()))
}

/// `keyObject.equals(otherKeyObject)`.
pub(crate) fn equals(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let other = arg(c, args, 0);
    let key = this_key(c, this)?;
    let Some(other_key) = key_object_key(c, other)? else {
        return Err(errors::invalid_type(
            c,
            other,
            "otherKeyObject",
            "an instance of KeyObject",
        ));
    };
    let equal = match (&*key, &*other_key) {
        (Key::Secret(left), Key::Secret(right)) => {
            left.len() == right.len() && openssl::memcmp::eq(left, right)
        }
        (Key::Asymmetric(left), Key::Asymmetric(right)) => left.equals(right),
        _ => false,
    };
    Ok(c.boolean(equal))
}

/// `secretKeyObject.symmetricKeySize`.
pub(crate) fn symmetric_key_size(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let key = this_key(c, this)?;
    let size = key.secret().map_or(0, <[u8]>::len);
    Ok(c.number(size as f64))
}

/// `asymmetricKeyObject.asymmetricKeyType`.
pub(crate) fn asymmetric_key_type(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let key = this_key(c, this)?;
    match key.asymmetric().and_then(OwnedKey::key_type) {
        Some(name) => Ok(c.string_rooted(name)),
        None => Ok(c.undefined()),
    }
}

/// The value of a public exponent's big-endian bytes, as a bigint.
fn exponent_bigint(c: &mut Context<'_>, bytes: &[u8]) -> Outcome {
    let value = bytes
        .iter()
        .fold(0i128, |value, byte| (value << u8::BITS) | i128::from(*byte));
    Ok(c.bigint_rooted(value))
}

/// `asymmetricKeyObject.asymmetricKeyDetails`.
pub(crate) fn asymmetric_key_details(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let key = this_key(c, this)?;
    let Some(owned) = key.asymmetric() else {
        return Ok(c.undefined());
    };
    let details = owned.details().map_err(|error| key_error(c, error))?;
    let result = c.object_rooted()?;
    if let Some(length) = details.modulus_length {
        let value = c.number(f64::from(length));
        put(c, result, "modulusLength", value)?;
    }
    if let Some(exponent) = &details.public_exponent {
        let value = exponent_bigint(c, exponent)?;
        put(c, result, "publicExponent", value)?;
    }
    if let Some(length) = details.divisor_length {
        let value = c.number(f64::from(length));
        put(c, result, "divisorLength", value)?;
    }
    if let Some(curve) = &details.named_curve {
        let value = c.string_rooted(curve);
        put(c, result, "namedCurve", value)?;
    }
    if let Some(hash) = &details.hash_algorithm {
        let value = c.string_rooted(hash);
        put(c, result, "hashAlgorithm", value)?;
    }
    if let Some(hash) = &details.mgf1_hash_algorithm {
        let value = c.string_rooted(hash);
        put(c, result, "mgf1HashAlgorithm", value)?;
    }
    if let Some(length) = details.salt_length {
        let value = c.number(f64::from(length));
        put(c, result, "saltLength", value)?;
    }
    Ok(result)
}

/// `secretKeyObject.export([options])`.
pub(crate) fn export_secret(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let options = arg(c, args, 0);
    let key = this_key(c, this)?;
    if !is_undefined(c, options) {
        object_argument(c, options, "options")?;
        let format = get(c, options, "format")?;
        let choice = c.string_text(format)?;
        match choice.as_deref() {
            Some("jwk") => return export_jwk(c, &key),
            Some("buffer") => {}
            None if is_undefined(c, format) => {}
            _ => {
                return Err(errors::invalid_value(
                    c,
                    format,
                    "options.format",
                    "must be one of: undefined, 'buffer', 'jwk'",
                ));
            }
        }
    }
    buffer(c, key.secret().unwrap_or_default().to_vec())
}

/// `publicKeyObject.export(options)` and `privateKeyObject.export(options)`.
pub(crate) fn export_asymmetric(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let options = arg(c, args, 0);
    let key = this_key(c, this)?;
    let owned = key
        .asymmetric()
        .ok_or_else(|| RootedError::host("asymmetric export of a secret key"))?;
    let public = owned.kind() == KeyKind::Public;
    if c.truthy_rooted(options)? {
        let format = get(c, options, "format")?;
        if c.string_text(format)?.as_deref() == Some("jwk") {
            let passphrase = get(c, options, "passphrase")?;
            ensure(!(!public && !is_undefined(c, passphrase)), || {
                errors::throw(
                    c,
                    CryptoError::IncompatibleKeyOptions("jwk", "does not support encryption"),
                )
            })?;
            return export_jwk(c, &key);
        }
    }
    let key_type = owned.key_type().unwrap_or_default();
    let encoding = parse_key_encoding(c, options, Some(key_type), Some(public), None)?;
    encode_key(c, &key, &encoding)
}

/// `KeyObject.from(cryptoKey)`.
pub(crate) fn from(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let key = arg(c, args, 0);
    match web::crypto_key_object(c, key)? {
        Some(object) => Ok(object),
        None => Err(errors::invalid_type(
            c,
            key,
            "key",
            "an instance of CryptoKey",
        )),
    }
}

/// `keyObject.toCryptoKey(algorithm, extractable, keyUsages)`.
pub(crate) fn to_crypto_key(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    this_key(c, this)?;
    let (algorithm, extractable, usages) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
    );
    web::key_object_to_crypto_key(c, this, algorithm, extractable, usages)
}

/// `isKeyObject(value)` (lib/internal/crypto/keys.js).
pub(crate) fn is_key_object(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 0);
    let found = key_object_key(c, value)?.is_some();
    Ok(c.boolean(found))
}
