//! Key arguments: the key a KeyObject, CryptoKey, PEM, DER or JWK input names, and the
//! KeyError each import failure raises.

use super::encoding::{parse_key_encoding, KeyEncoding, KeyFormat};
use super::jwk::import_jwk;
use super::{key_of, Key};
use crate::modules::crypto_asymmetric::{Format, KeyError, KeyKind, OwnedKey};
use crate::modules::crypto_node::errors::CryptoError;
use crate::modules::crypto_node::{
    accepts, binary_like, errors, is_any_buffer, is_view, object_argument,
};
use crate::modules::js::{get, is_string, Context};
use quench_runtime::{RootId, RootedError};
use std::sync::Arc;
use crate::modules::node_errors_shared_vm::ensure;

/// What a key argument is for (`kCreatePublic`, `kConsumePrivate`, ...).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyUse {
    CreatePublic,
    CreatePrivate,
    ConsumePublic,
    ConsumePrivate,
}

impl KeyUse {
    fn expected(self) -> &'static str {
        match self {
            Self::CreatePrivate => accepts::BINARY_LIKE,
            Self::CreatePublic
            | Self::ConsumePublic
            | Self::ConsumePrivate => accepts::KEY_LIKE,
        }
    }

    fn public(self) -> Option<bool> {
        match self {
            Self::CreatePrivate | Self::ConsumePrivate => Some(false),
            Self::CreatePublic
            | Self::ConsumePublic => None,
        }
    }

    fn kind(self) -> KeyKind {
        match self {
            Self::CreatePublic | Self::ConsumePublic => KeyKind::Public,
            Self::CreatePrivate | Self::ConsumePrivate => KeyKind::Private,
        }
    }
}

/// The KeyObject handle `prepareAsymmetricKey` takes from a KeyObject or CryptoKey.
fn key_object_for(
    c: &mut Context<'_>,
    value: RootId,
    key: Arc<Key>,
    key_use: KeyUse,
) -> Result<Arc<Key>, RootedError> {
    if key_use == KeyUse::CreatePrivate {
        return Err(errors::invalid_type(c, value, "key", accepts::BINARY_LIKE));
    }
    let type_name = key.type_name();
    if type_name != "private" {
        if matches!(key_use, KeyUse::ConsumePrivate | KeyUse::CreatePublic) {
            return Err(errors::throw(
                c,
                CryptoError::InvalidKeyObjectType(type_name, "private"),
            ));
        }
        if type_name != "public" {
            return Err(errors::throw(
                c,
                CryptoError::InvalidKeyObjectType(type_name, "private or public"),
            ));
        }
    }
    Ok(key)
}

/// Node's `prepareAsymmetricKey` and the parse that follows it: the key `value` names.
pub(crate) fn asymmetric_key(
    c: &mut Context<'_>,
    value: RootId,
    key_use: KeyUse,
) -> Result<Arc<Key>, RootedError> {
    if let Some(key) = key_of(c, value)? {
        return key_object_for(c, value, key, key_use);
    }
    let undefined = c.undefined();
    if is_string(c, value) || is_view(c, value)? || is_any_buffer(c, value)? {
        let data = binary_like(c, value, "key", undefined)?;
        let encoding = KeyEncoding {
            format: KeyFormat::Pem,
            encoding: None,
            cipher: None,
            passphrase: None,
        };
        return import(c, &data, &encoding, key_use);
    }
    ensure(!c.is_object_rooted(value)?, || errors::invalid_type(c, value, "key", key_use.expected()))?;
    key_option_argument(c, value, key_use)
}

/// The `{ key, format, encoding }` object form of a key argument.
fn key_option_argument(
    c: &mut Context<'_>,
    value: RootId,
    key_use: KeyUse,
) -> Result<Arc<Key>, RootedError> {
    let data = get(c, value, "key")?;
    if let Some(key) = key_of(c, data)? {
        return key_object_for(c, data, key, key_use);
    }
    let format = get(c, value, "format")?;
    if c.string_text(format)?.as_deref() == Some("jwk") {
        object_argument(c, data, "key.key")?;
        return import_jwk(c, data, key_use.kind()).map(Arc::new);
    }
    let string_or_buffer = is_string(c, data) || is_view(c, data)? || is_any_buffer(c, data)?;
    ensure(!string_or_buffer, || errors::invalid_type(c, data, "key.key", key_use.expected()))?;
    let text_encoding = get(c, value, "encoding")?;
    let bytes = binary_like(c, data, "key", text_encoding)?;
    let encoding = parse_key_encoding(c, value, None, key_use.public(), None)?;
    import(c, &bytes, &encoding, key_use)
}

fn import(
    c: &mut Context<'_>,
    data: &[u8],
    encoding: &KeyEncoding,
    key_use: KeyUse,
) -> Result<Arc<Key>, RootedError> {
    let format = match encoding.format {
        KeyFormat::Der => Format::Der,
        KeyFormat::Pem
        | KeyFormat::Jwk => Format::Pem,
    };
    let kind = key_use.kind();
    let imported = OwnedKey::import(
        kind,
        data,
        format,
        encoding.encoding,
        encoding.passphrase.as_deref(),
        None,
    );
    // A public key may be read from private key input; consuming keeps the private half.
    let imported = match (imported, key_use) {
        (Err(_), KeyUse::ConsumePublic) => OwnedKey::import(
            KeyKind::Private,
            data,
            format,
            encoding.encoding,
            encoding.passphrase.as_deref(),
            None,
        ),
        (imported, _) => imported,
    };
    let key = imported.map_err(|error| key_error(c, error))?;
    Ok(Arc::new(Key::Asymmetric(key)))
}

/// A KeyError as the error Node raises for it.
pub(crate) fn key_error(c: &mut Context<'_>, error: KeyError) -> RootedError {
    match error {
        KeyError::OpenSsl(stack) => errors::openssl(c, stack),
        KeyError::InvalidJwk => errors::throw(c, CryptoError::InvalidJwk),
        KeyError::InvalidCurve(_) | KeyError::UnsupportedJwkCurve(_) => {
            errors::throw(c, CryptoError::InvalidCurve)
        }
        KeyError::UnsupportedJwkKeyType => errors::throw(c, CryptoError::JwkUnsupportedKeyType),
        KeyError::MissingPassphrase => errors::throw(c, CryptoError::MissingPassphrase),
        KeyError::Unsupported(message) => errors::throw(c, CryptoError::Plain(message)),
        other => {
            let message = format!("{other:?}");
            match c.error_rooted(&message) {
                Ok(error) => c.throw(error),
                Err(error) => error,
            }
        }
    }
}
