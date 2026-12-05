//! Creating keys from material, and generating secret keys.

use super::input::{KeyUse, asymmetric_key, key_error};
use super::{Key, key_object, key_of};
use crate::modules::crypto_asymmetric::KeyKind;
use crate::modules::crypto_node::{
    accepts, buffer_bytes, callback_argument, complete, errors, integer_argument, object_argument,
    random, string_argument, string_bytes,
};
use crate::modules::crypto_secret_material::Material;
use crate::modules::js::{Context, Outcome, THIRD_ARGUMENT, arg, get, is_string};
use quench_runtime::{RootId, RootedError};
use std::sync::Arc;

/// The AES key sizes `generateKey('aes')` accepts, in bits.
const AES_KEY_BITS: [f64; 3] = [128.0, 192.0, 256.0];
/// The bit range `generateKey('hmac')` accepts.
const HMAC_MIN_BITS: f64 = 8.0;
const HMAC_MAX_BITS: f64 = i32::MAX as f64;

/// `crypto.createSecretKey(key[, encoding])`.
pub(crate) fn create_secret_key(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (key, encoding) = (arg(c, args, 0), arg(c, args, 1));
    let bytes = if is_string(c, key) {
        string_bytes(c, key, encoding)?
    } else {
        match buffer_bytes(c, key) {
            Some(bytes) if key_of(c, key)?.is_none() => bytes,
            _ => {
                return Err(errors::invalid_type(c, key, "key", accepts::BUFFER_SOURCE));
            }
        }
    };
    key_object(c, Arc::new(Key::Secret(Material::new(bytes))))
}

/// `crypto.createPublicKey(key)`: a public key, derived from a private one when given one.
pub(crate) fn create_public_key(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 0);
    let key = asymmetric_key(c, value, KeyUse::CreatePublic)?;
    let public = match key.asymmetric() {
        Some(owned) if owned.kind() == KeyKind::Private => {
            let public = owned.to_public().map_err(|error| key_error(c, error))?;
            Arc::new(Key::Asymmetric(public))
        }
        _ => key,
    };
    key_object(c, public)
}

/// `crypto.createPrivateKey(key)`.
pub(crate) fn create_private_key(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 0);
    let key = asymmetric_key(c, value, KeyUse::CreatePrivate)?;
    key_object(c, key)
}

fn secret_key_length(
    c: &mut Context<'_>,
    key_type: RootId,
    options: RootId,
) -> Result<usize, RootedError> {
    let name = string_argument(c, key_type, "type")?;
    object_argument(c, options, "options")?;
    let length = get(c, options, "length")?;
    match name.as_str() {
        "hmac" => {
            let bits = integer_argument(c, length, "options.length", HMAC_MIN_BITS, HMAC_MAX_BITS)?;
            Ok(bits as usize / u8::BITS as usize)
        }
        "aes" => {
            let bits = c.rooted_value(length).and_then(|value| value.as_number());
            match bits.filter(|bits| AES_KEY_BITS.contains(bits)) {
                Some(bits) => Ok(bits as usize / u8::BITS as usize),
                None => Err(errors::invalid_value(
                    c,
                    length,
                    "options.length",
                    "must be one of: 128, 192, 256",
                )),
            }
        }
        _ => Err(errors::invalid_value(
            c,
            key_type,
            "type",
            "must be a supported key type",
        )),
    }
}

fn random_secret(c: &mut Context<'_>, length: usize) -> Outcome {
    let mut bytes = vec![0; length];
    random::fill(&mut bytes).map_err(|stack| errors::openssl(c, stack))?;
    key_object(c, Arc::new(Key::Secret(Material::new(bytes))))
}

/// `crypto.generateKeySync(type, options)`.
pub(crate) fn generate_key_sync(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (key_type, options) = (arg(c, args, 0), arg(c, args, 1));
    let length = secret_key_length(c, key_type, options)?;
    random_secret(c, length)
}

/// `crypto.generateKey(type, options, callback)`.
pub(crate) fn generate_key(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (key_type, mut options, mut callback) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
    );
    if c.is_callable_rooted(options)? {
        callback = options;
        options = c.undefined();
    }
    let callback = callback_argument(c, callback, "callback")?;
    let length = secret_key_length(c, key_type, options)?;
    let result = random_secret(c, length).map(|key| vec![key]);
    complete(c, callback, result)
}
