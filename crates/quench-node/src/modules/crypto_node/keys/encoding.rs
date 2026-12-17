//! Key encodings: the `parseKeyEncoding` options, and encoding a key for export.

use super::input::key_error;
use super::jwk::export_jwk;
use super::Key;
use crate::modules::crypto_asymmetric::{Encoding, Format, KeyKind};
use crate::modules::crypto_node::errors::CryptoError;
use crate::modules::crypto_node::{
    binary_like, buffer, buffer_bytes, cipher, errors, object_argument,
};
use crate::modules::js::{get, is_nullish, is_string, is_undefined, Context, Outcome};
use crate::modules::node_errors_shared_vm::ensure;
use quench_runtime::{RootId, RootedError};

/// A key's encoding options, as `parseKeyEncoding` reads them.
pub(super) struct KeyEncoding {
    pub(super) format: KeyFormat,
    pub(super) encoding: Option<Encoding>,
    pub(super) cipher: Option<String>,
    pub(super) passphrase: Option<Vec<u8>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum KeyFormat {
    Pem,
    Der,
    Jwk,
}

/// `options.name`, or `options.object.name` for a nested encoding.
fn option_name(name: &str, object: Option<&str>) -> String {
    match object {
        Some(object) => format!("options.{object}.{name}"),
        None => format!("options.{name}"),
    }
}

fn encoding_name(encoding: Encoding) -> &'static str {
    match encoding {
        Encoding::Pkcs1 => "pkcs1",
        Encoding::Pkcs8 => "pkcs8",
        Encoding::Spki => "spki",
        Encoding::Sec1 => "sec1",
    }
}

/// `parseKeyEncoding(options, keyType, isPublic, objName)`; `key_type` is `None` for input.
pub(super) fn parse_key_encoding(
    c: &mut Context<'_>,
    options: RootId,
    key_type: Option<&str>,
    public: Option<bool>,
    object: Option<&str>,
) -> Result<KeyEncoding, RootedError> {
    object_argument(c, options, "options")?;
    let input = key_type.is_none();
    let format = key_format(c, options, input, object)?;
    let encoding = encoding_type(c, options, key_type, public, format, input, object)?;
    let (cipher, passphrase) = if public == Some(true) {
        (None, None)
    } else {
        protection(c, options, input, format, encoding, object)?
    };
    Ok(KeyEncoding {
        format,
        encoding,
        cipher,
        passphrase,
    })
}

/// The `format` option: PEM when input omits it, else PEM, DER or JWK.
fn key_format(
    c: &mut Context<'_>,
    options: RootId,
    input: bool,
    object: Option<&str>,
) -> Result<KeyFormat, RootedError> {
    let format_value = get(c, options, "format")?;
    match c.string_text(format_value)?.as_deref() {
        None if is_undefined(c, format_value) && input => Ok(KeyFormat::Pem),
        Some("pem") => Ok(KeyFormat::Pem),
        Some("der") => Ok(KeyFormat::Der),
        Some("jwk") => Ok(KeyFormat::Jwk),
        _ => Err(errors::invalid_value(
            c,
            format_value,
            &option_name("format", object),
            "is invalid",
        )),
    }
}

/// The `type` option: the encoding the key needs, `None` when it omits one it does not need.
fn encoding_type(
    c: &mut Context<'_>,
    options: RootId,
    key_type: Option<&str>,
    public: Option<bool>,
    format: KeyFormat,
    input: bool,
    object: Option<&str>,
) -> Result<Option<Encoding>, RootedError> {
    let required = (!input || format == KeyFormat::Der) && format != KeyFormat::Jwk;
    let type_value = get(c, options, "type")?;
    let type_text = c.string_text(type_value)?;
    let encoding = match type_text.as_deref() {
        None if is_undefined(c, type_value) && !required => None,
        Some("pkcs1") => {
            require_key_type(c, key_type, "pkcs1", "rsa", "can only be used for RSA keys")?;
            Some(Encoding::Pkcs1)
        }
        Some("spki") if public != Some(false) => Some(Encoding::Spki),
        Some("pkcs8") if public != Some(true) => Some(Encoding::Pkcs8),
        Some("sec1") if public != Some(true) => {
            require_key_type(c, key_type, "sec1", "ec", "can only be used for EC keys")?;
            Some(Encoding::Sec1)
        }
        _ => {
            return Err(errors::invalid_value(
                c,
                type_value,
                &option_name("type", object),
                "is invalid",
            ));
        }
    };
    Ok(encoding)
}

/// Fails when the key type the caller named is not `required`, the one `name` option needs.
fn require_key_type(
    c: &mut Context<'_>,
    key_type: Option<&str>,
    name: &'static str,
    required: &str,
    reason: &'static str,
) -> Result<(), RootedError> {
    if key_type.is_some_and(|key_type| key_type != required) {
        Err(errors::throw(
            c,
            CryptoError::IncompatibleKeyOptions(name, reason),
        ))
    } else {
        Ok(())
    }
}

/// The cipher and passphrase of a key's encoding; only a key that is not public carries them.
fn protection(
    c: &mut Context<'_>,
    options: RootId,
    input: bool,
    format: KeyFormat,
    encoding: Option<Encoding>,
    object: Option<&str>,
) -> Result<(Option<String>, Option<Vec<u8>>), RootedError> {
    let cipher_value = get(c, options, "cipher")?;
    let passphrase_value = get(c, options, "passphrase")?;
    let encoding_value = get(c, options, "encoding")?;
    let cipher = if input {
        None
    } else {
        output_cipher(c, cipher_value, passphrase_value, format, encoding, object)?
    };
    check_passphrase(c, passphrase_value, input, cipher.is_some(), object)?;
    let passphrase = if is_undefined(c, passphrase_value) {
        None
    } else {
        Some(binary_like(
            c,
            passphrase_value,
            "key.passphrase",
            encoding_value,
        )?)
    };
    Ok((cipher, passphrase))
}

/// A passphrase, when the key carries one, must be a string or a buffer.
fn check_passphrase(
    c: &mut Context<'_>,
    passphrase_value: RootId,
    input: bool,
    ciphered: bool,
    object: Option<&str>,
) -> Result<(), RootedError> {
    let string_or_buffer =
        is_string(c, passphrase_value) || buffer_bytes(c, passphrase_value).is_some();
    let checked = if input {
        !is_undefined(c, passphrase_value)
    } else {
        ciphered
    };
    if checked && !string_or_buffer {
        return Err(errors::invalid_value(
            c,
            passphrase_value,
            &option_name("passphrase", object),
            "is invalid",
        ));
    }
    Ok(())
}

/// The cipher an exported key is encrypted with, checked against its format and encoding.
fn output_cipher(
    c: &mut Context<'_>,
    cipher_value: RootId,
    passphrase_value: RootId,
    format: KeyFormat,
    encoding: Option<Encoding>,
    object: Option<&str>,
) -> Result<Option<String>, RootedError> {
    if is_nullish(c, cipher_value) {
        ensure(is_undefined(c, passphrase_value), || {
            errors::invalid_value(
                c,
                cipher_value,
                &option_name("cipher", object),
                "is invalid",
            )
        })?;
        return Ok(None);
    }
    let Some(name) = c.string_text(cipher_value)? else {
        return Err(errors::invalid_value(
            c,
            cipher_value,
            &option_name("cipher", object),
            "is invalid",
        ));
    };
    if format == KeyFormat::Der && matches!(encoding, Some(Encoding::Pkcs1 | Encoding::Sec1)) {
        let name = encoding.map(encoding_name).unwrap_or_default();
        return Err(errors::throw(
            c,
            CryptoError::IncompatibleKeyOptions(name, "does not support encryption"),
        ));
    }
    Ok(Some(name))
}

/// Encoded key bytes as `export` returns them: PEM as a string, DER as a Buffer.
fn encoded(c: &mut Context<'_>, bytes: Vec<u8>, format: KeyFormat) -> Outcome {
    match format {
        KeyFormat::Pem => Ok(c.string_rooted(&String::from_utf8_lossy(&bytes))),
        KeyFormat::Der | KeyFormat::Jwk => buffer(c, bytes),
    }
}

/// An asymmetric key encoded as `encoding` describes.
pub(super) fn encode_key(c: &mut Context<'_>, key: &Key, encoding: &KeyEncoding) -> Outcome {
    let Some(owned) = key.asymmetric() else {
        return Err(errors::throw(
            c,
            CryptoError::Plain("Secret keys have no asymmetric encoding"),
        ));
    };
    if encoding.format == KeyFormat::Jwk {
        return export_jwk(c, key);
    }
    if let Some(cipher) = &encoding.cipher {
        if cipher::cipher_by_name(cipher).is_none() {
            return Err(errors::throw(c, CryptoError::UnknownCipher));
        }
    }
    let format = if encoding.format == KeyFormat::Der {
        Format::Der
    } else {
        Format::Pem
    };
    let kind = encoding.encoding.unwrap_or_else(|| {
        if owned.kind() == KeyKind::Public {
            Encoding::Spki
        } else {
            Encoding::Pkcs8
        }
    });
    let bytes = owned.export(
        format,
        kind,
        encoding.cipher.as_deref(),
        encoding.passphrase.as_deref(),
    );
    let bytes = bytes.map_err(|error| key_error(c, error))?;
    encoded(c, bytes, encoding.format)
}
