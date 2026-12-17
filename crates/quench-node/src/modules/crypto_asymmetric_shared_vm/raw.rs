//! Raw key import: a key given as its bare bytes, with the algorithm it is of.
use super::super::crypto_asymmetric::RawFormat;
use super::*;
use crate::modules::node_errors_shared_vm::{throw_plain_coded, ErrorClass};

/// The native format codes of raw key bytes: the public, private and seed encodings.
const RAW_PUBLIC: u32 = 3;
const RAW_PRIVATE: u32 = 4;
const RAW_SEED: u32 = 5;

/// The algorithm names a raw key may be imported as.
const RAW_KEY_TYPES: &[&str] = &[
    "rsa",
    "rsa-pss",
    "dsa",
    "dh",
    "ec",
    "ed25519",
    "ed448",
    "x25519",
    "x448",
    "ml-dsa-44",
    "ml-dsa-65",
    "ml-dsa-87",
    "ml-kem-512",
    "ml-kem-768",
    "ml-kem-1024",
    "slh-dsa-sha2-128s",
    "slh-dsa-sha2-128f",
    "slh-dsa-shake-128s",
    "slh-dsa-shake-128f",
    "slh-dsa-sha2-192s",
    "slh-dsa-sha2-192f",
    "slh-dsa-shake-192s",
    "slh-dsa-shake-192f",
    "slh-dsa-sha2-256s",
    "slh-dsa-sha2-256f",
    "slh-dsa-shake-256s",
    "slh-dsa-shake-256f",
];

/// The raw format a native format code names, if it names one.
pub(super) fn raw_format(code: u32) -> Option<RawFormat> {
    match code {
        RAW_PUBLIC => Some(RawFormat::Public),
        RAW_PRIVATE => Some(RawFormat::Private),
        RAW_SEED => Some(RawFormat::Seed),
        _ => None,
    }
}

/// A raw key of the named algorithm, from its bytes.
pub(super) fn import_raw(
    c: &mut Context<'_>,
    kind: KeyKind,
    bytes: &[u8],
    format: RawFormat,
    algorithm: RootId,
    named_curve: RootId,
) -> Result<Arc<OwnedKey>, RootedError> {
    let algorithm = raw_algorithm(c, algorithm)?;
    let named_curve = optional_string(c, named_curve)?;
    let owned = OwnedKey::import_raw(kind, bytes, format, &algorithm, named_curve.as_deref())
        .map_err(|e| native_error(c, e))?;
    Ok(Arc::new(owned))
}

/// The algorithm a raw key is of: a string naming one of `RAW_KEY_TYPES`.
fn raw_algorithm(c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
    let algorithm = optional_string(c, value)?.ok_or_else(|| {
        throw_plain_coded(
            c,
            ErrorClass::TypeError,
            codes::INVALID_ARG_TYPE,
            "Raw key type must be a string",
        )
    })?;
    if !RAW_KEY_TYPES.contains(&algorithm.as_str()) {
        let received = algorithm.split('\0').next().unwrap_or(&algorithm);
        return Err(throw_plain_coded(
            c,
            ErrorClass::TypeError,
            codes::INVALID_ARG_VALUE,
            &format!("Invalid asymmetricKeyType: {received}"),
        ));
    }
    Ok(algorithm)
}
