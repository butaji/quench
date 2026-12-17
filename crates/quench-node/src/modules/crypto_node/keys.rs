//! `KeyObject` and its secret, public and private classes; key creation, generation and
//! export in PEM, DER and JWK.

#[path = "keys/classes.rs"]
mod classes;
#[path = "keys/create.rs"]
mod create;
#[path = "keys/encoding.rs"]
mod encoding;
#[path = "keys/input.rs"]
mod input;
#[path = "keys/jwk.rs"]
mod jwk;
#[path = "keys/members.rs"]
mod members;
#[path = "keys/pair_request.rs"]
mod pair_request;
#[path = "keys/pairs.rs"]
mod pairs;

pub(crate) use classes::{build, internal_module};
pub(crate) use create::{
    create_private_key, create_public_key, create_secret_key, generate_key, generate_key_sync,
};
pub(crate) use input::{asymmetric_key, key_error, KeyUse};
pub(crate) use jwk::{export_jwk, import_jwk};
pub(crate) use members::{
    asymmetric_key_details, asymmetric_key_type, constructor, equals, export_asymmetric,
    export_secret, from, get_type, is_key_object, symmetric_key_size, to_crypto_key,
};
pub(crate) use pairs::{generate_key_pair, generate_key_pair_sync};

use super::errors::{self, CryptoError};
use super::{with_native, Class, Native};
use crate::modules::crypto_asymmetric::{KeyKind, OwnedKey};
use crate::modules::crypto_secret_material::Material;
use crate::modules::event_target_shared_vm::{Attrs, Key as PropertyKey};
use crate::modules::host_members::define_data;
use crate::modules::js::{get, is_string, Context, Outcome};
use quench_runtime::{RootId, RootedError};
use std::sync::Arc;

/// Key material: a secret's bytes, or an OpenSSL key pair half.
pub(crate) enum Key {
    Secret(Material),
    Asymmetric(OwnedKey),
}

impl Key {
    pub(crate) fn type_name(&self) -> &'static str {
        match self {
            Self::Secret(_) => "secret",
            Self::Asymmetric(key) if key.kind() == KeyKind::Public => "public",
            Self::Asymmetric(_) => "private",
        }
    }

    pub(crate) fn asymmetric(&self) -> Option<&OwnedKey> {
        match self {
            Self::Asymmetric(key) => Some(key),
            Self::Secret(_) => None,
        }
    }

    pub(crate) fn secret(&self) -> Option<&[u8]> {
        match self {
            Self::Secret(bytes) => Some(bytes),
            Self::Asymmetric(_) => None,
        }
    }
}

/// A KeyObject over `key`, of the class its type names.
pub(crate) fn key_object(c: &mut Context<'_>, key: Arc<Key>) -> Outcome {
    let class = match key.type_name() {
        "secret" => Class::SecretKeyObject,
        "public" => Class::PublicKeyObject,
        _ => Class::PrivateKeyObject,
    };
    let constructor = super::class(c, class)?;
    let prototype = get(c, constructor, "prototype")?;
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    let symbol = super::intrinsics(c)?.key_type;
    let type_name = c.string_rooted(key.type_name());
    define_data(
        c,
        object,
        &[(PropertyKey::Rooted(symbol), type_name)],
        Attrs::ENUMERABLE,
    )?;
    super::attach(c, object, Native::Key(key))?;
    Ok(object)
}

/// The key a KeyObject holds.
pub(crate) fn key_object_key(
    c: &mut Context<'_>,
    value: RootId,
) -> Result<Option<Arc<Key>>, RootedError> {
    let key = with_native(c, value, |native| match native {
        Native::Key(key) => Some(key.clone()),
        Native::Cipher(..)
        | Native::Signer(..)
        | Native::Ecdh(..)
        | Native::DiffieHellman(..)
        | Native::Certificate(..)
        | Native::CryptoKey(..) => None,
    })?;
    Ok(key.flatten())
}

/// The key a KeyObject or CryptoKey holds.
pub(crate) fn key_of(c: &mut Context<'_>, value: RootId) -> Result<Option<Arc<Key>>, RootedError> {
    if let Some(key) = key_object_key(c, value)? {
        return Ok(Some(key));
    }
    match super::web::crypto_key_object(c, value)? {
        Some(object) => key_object_key(c, object),
        None => Ok(None),
    }
}

fn this_key(c: &mut Context<'_>, this: RootId) -> Result<Arc<Key>, RootedError> {
    match key_object_key(c, this)? {
        Some(key) => Ok(key),
        None => Err(errors::throw(c, CryptoError::InvalidThis("KeyObject"))),
    }
}

/// The bytes of a secret KeyObject; a non-secret KeyObject is the wrong type.
pub(crate) fn key_object_secret(
    c: &mut Context<'_>,
    value: RootId,
) -> Result<Option<Vec<u8>>, RootedError> {
    let Some(key) = key_object_key(c, value)? else {
        return Ok(None);
    };
    match key.secret() {
        Some(bytes) => Ok(Some(bytes.to_vec())),
        None => Err(errors::throw(
            c,
            CryptoError::InvalidKeyObjectType(key.type_name(), "secret"),
        )),
    }
}

/// Node's `prepareSecretKey`: a secret KeyObject or CryptoKey, a string under `encoding`,
/// or bytes.
pub(crate) fn prepare_secret_key(
    c: &mut Context<'_>,
    value: RootId,
    encoding: RootId,
) -> Result<Vec<u8>, RootedError> {
    if let Some(key) = key_of(c, value)? {
        return match key.secret() {
            Some(bytes) => Ok(bytes.to_vec()),
            None => Err(errors::throw(
                c,
                CryptoError::InvalidKeyObjectType(key.type_name(), "secret"),
            )),
        };
    }
    if is_string(c, value) {
        return super::string_bytes(c, value, encoding);
    }
    super::buffer_bytes(c, value)
        .ok_or_else(|| errors::invalid_type(c, value, "key", super::accepts::KEY_LIKE))
}
