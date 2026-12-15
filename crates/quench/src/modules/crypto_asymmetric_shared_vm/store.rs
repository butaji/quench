//! File-backed private key URLs: the STORE record Node's prepareAsymmetricKey() builds,
//! read from its file as PEM.
use super::*;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

/// Imports the private key a STORE `record` (`{ uri, properties }`, or a bare URI string)
/// names. File URLs have already been converted to paths by fileURLToPath(), while provider
/// URIs remain strings. The OpenSSL STORE API is not exposed by openssl-rs, so the common
/// file-backed case is supported here and its PEM bytes go through the ordinary importer.
pub(super) fn import_store_uri(
    c: &mut Context<'_>,
    kind: KeyKind,
    record: RootId,
    passphrase: RootId,
) -> Result<Arc<OwnedKey>, RootedError> {
    if kind != KeyKind::Private {
        return Err(throw_plain_coded(
            c,
            ErrorClass::TypeError,
            codes::INVALID_ARG_TYPE,
            "Private key URL cannot be used as a public key",
        ));
    }
    let path = store_file_path(c, record)?;
    let data = std::fs::read(path).map_err(|error| {
        throw_plain_coded(
            c,
            ErrorClass::Error,
            codes::CRYPTO_OPERATION_FAILED,
            &error.to_string(),
        )
    })?;
    let passphrase = optional_bytes(c, passphrase);
    // Node reports an explicit missing-passphrase error for encrypted
    // file-backed keys before the STORE boundary can expose the decoder's own.
    if is_encrypted_pem(&data) && passphrase.is_none() {
        return Err(native_error(c, KeyError::MissingPassphrase));
    }
    let owned = OwnedKey::import(kind, &data, Format::Pem, None, passphrase.as_deref(), None)
        .map_err(|error| store_import_error(c, error, passphrase.is_some()))?;
    Ok(Arc::new(owned))
}

/// Whether PEM bytes hold an encrypted private key.
fn is_encrypted_pem(data: &[u8]) -> bool {
    data.windows(b"-----BEGIN ENCRYPTED PRIVATE KEY-----".len())
        .any(|window| window == b"-----BEGIN ENCRYPTED PRIVATE KEY-----")
        || data
            .windows(b"Proc-Type: 4,ENCRYPTED".len())
            .any(|window| window == b"Proc-Type: 4,ENCRYPTED")
}

/// The error a file-backed key that OpenSSL's decoder rejected reports: OpenSSL's generic
/// stack when no passphrase was given is replaced by the store's own message.
fn store_import_error(c: &mut Context<'_>, error: KeyError, has_passphrase: bool) -> RootedError {
    match error {
        error @ KeyError::MissingPassphrase => native_error(c, error),
        KeyError::OpenSsl(_) if !has_passphrase => throw_plain_coded(
            c,
            ErrorClass::Error,
            codes::CRYPTO_OPERATION_FAILED,
            "Unable to load private key from store URI",
        ),
        error => native_error(c, error),
    }
}

/// The local file a STORE record's URI names: an absolute path, or a `file:` URL.
fn store_file_path(c: &mut Context<'_>, record: RootId) -> Result<std::path::PathBuf, RootedError> {
    let uri = store_uri(c, record)?;
    let path = std::path::PathBuf::from(&uri);
    let path = if path.is_absolute() {
        Some(path)
    } else {
        url::Url::parse(&uri)
            .ok()
            .and_then(|url| url.to_file_path().ok())
    };
    let Some(path) = path else {
        return Err(throw_plain_coded(
            c,
            ErrorClass::Error,
            codes::OSSL_OSSL_STORE_UNSUPPORTED,
            "No store loader is available for this key URI",
        ));
    };
    Ok(path)
}

/// A STORE record's URI: the record itself when it is a string, else its `uri` member.
fn store_uri(c: &mut Context<'_>, record: RootId) -> Result<String, RootedError> {
    if let Some(uri) = c.string_text(record)? {
        return Ok(uri);
    }
    let key = c.string_rooted("uri");
    let uri = c.get_property_rooted(record, key)?;
    c.string_text(uri)?.ok_or_else(|| {
        throw_plain_coded(
            c,
            ErrorClass::TypeError,
            codes::INVALID_ARG_TYPE,
            "Key URL must be a string",
        )
    })
}
