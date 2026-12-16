//! `deriveBits` and `deriveKey`: HKDF and PBKDF2 output, and ECDH shared secrets, and the
//! key a derivation imports from them.

use super::*;
use crate::modules::node_errors_shared_vm::ensure;

pub(super) fn derive_bits_body(c: &mut Context<'_>, call: Call, args: &[RootId]) -> Outcome {
    let algorithm_value = arg(c, args, 0);
    let (_, key, algorithm, _, usages) = call.crypto_key(c, args, Arg::Second)?;
    let length = argument(c, args, Arg::Third);
    let length = length_argument(c, length)?;
    let normalized = normalize(c, algorithm_value, Operation::DeriveBits)?;
    ensure(!usages.contains(&Usage::DeriveBits), || {
        errors::dom(
            c,
            "baseKey does not have deriveBits usage",
            "InvalidAccessError",
        )
    })?;
    let bits = derive_bits(c, &normalized, &key, &algorithm, length)?;
    array_buffer(c, bits)
}

fn derive_bits(
    c: &mut Context<'_>,
    normalized: &Normalized,
    key: &Key,
    algorithm: &KeyAlgorithm,
    length: Option<u32>,
) -> Result<Vec<u8>, RootedError> {
    if normalized.algorithm != algorithm.algorithm {
        return Err(errors::dom(
            c,
            "Key algorithm mismatch",
            "InvalidAccessError",
        ));
    }
    match normalized.algorithm {
        Algorithm::Hkdf | Algorithm::Pbkdf2 => derive_kdf_bits(c, normalized, key, length),
        Algorithm::RsassaPkcs1
        | Algorithm::RsaPss
        | Algorithm::RsaOaep
        | Algorithm::Ecdsa
        | Algorithm::Ecdh
        | Algorithm::AesCtr
        | Algorithm::AesCbc
        | Algorithm::AesGcm
        | Algorithm::AesKw
        | Algorithm::Hmac
        | Algorithm::Ed25519
        | Algorithm::Ed448
        | Algorithm::X25519
        | Algorithm::X448 => derive_ecdh_bits(c, normalized, key, algorithm, length),
    }
}

/// HKDF and PBKDF2 output: a whole number of bytes, keyed by the base key's secret.
fn derive_kdf_bits(
    c: &mut Context<'_>,
    normalized: &Normalized,
    key: &Key,
    length: Option<u32>,
) -> Result<Vec<u8>, RootedError> {
    let Some(length) = length else {
        return Err(errors::dom(c, "length cannot be null", "OperationError"));
    };
    if length % BITS_PER_BYTE != 0 {
        return Err(errors::dom(
            c,
            "length must be a multiple of 8",
            "OperationError",
        ));
    }
    let bytes = (length / BITS_PER_BYTE) as usize;
    let secret = key.secret().unwrap_or_default();
    if normalized.algorithm == Algorithm::Hkdf {
        let hash = hash_member(c, normalized, "HkdfParams")?;
        let salt = bytes_member(c, normalized, "HkdfParams", "salt")?;
        let info = bytes_member(c, normalized, "HkdfParams", "info")?;
        kdf::hkdf_derive(c, hash.openssl(), secret, &salt, &info, bytes)
            .map_err(|_| operation_failed(c))
    } else {
        pbkdf2_bits(c, normalized, secret, bytes)
    }
}

fn pbkdf2_bits(
    c: &mut Context<'_>,
    normalized: &Normalized,
    secret: &[u8],
    bytes: usize,
) -> Result<Vec<u8>, RootedError> {
    let hash = hash_member(c, normalized, "Pbkdf2Params")?;
    let salt = bytes_member(c, normalized, "Pbkdf2Params", "salt")?;
    let iterations = number_member(c, normalized, "Pbkdf2Params", "iterations")? as u32;
    if iterations == 0 {
        return Err(errors::dom(
            c,
            "iterations cannot be zero",
            "OperationError",
        ));
    }
    kdf::pbkdf2_derive(c, hash.openssl(), secret, &salt, iterations, bytes)
        .map_err(|_| operation_failed(c))
}

/// An ECDH shared secret between the base private key and the named public key.
fn derive_ecdh_bits(
    c: &mut Context<'_>,
    normalized: &Normalized,
    key: &Key,
    algorithm: &KeyAlgorithm,
    length: Option<u32>,
) -> Result<Vec<u8>, RootedError> {
    let public = member(c, normalized, "EcdhKeyDeriveParams", "public")?;
    let public_key = ecdh_public_key(c, public, algorithm)?;
    let (Some(private), Some(public)) = (key.asymmetric(), public_key.asymmetric()) else {
        return Err(operation_failed(c));
    };
    let secret = dh::derive(private, public).map_err(|_| operation_failed(c))?;
    truncate_derived_bits(c, secret, length)
}

/// The public key an ECDH derivation names: a public key of the base key's algorithm and
/// curve.
fn ecdh_public_key(
    c: &mut Context<'_>,
    public: RootId,
    algorithm: &KeyAlgorithm,
) -> Result<Arc<Key>, RootedError> {
    let Some((public_key, public_algorithm, ..)) = crypto_key_state(c, public)? else {
        let message = "Failed to normalize algorithm: algorithm.public is not of type CryptoKey.";
        return Err(errors::throw(
            c,
            CryptoError::InvalidArgTypeMessage(message.to_owned()),
        ));
    };
    if public_key.type_name() != "public" {
        return Err(errors::dom(
            c,
            "algorithm.public must be a public key",
            "InvalidAccessError",
        ));
    }
    if public_algorithm.algorithm != algorithm.algorithm {
        return Err(errors::dom(
            c,
            "The public and private keys must be of the same type",
            "InvalidAccessError",
        ));
    }
    if public_algorithm.curve != algorithm.curve {
        return Err(errors::dom(c, "Named curve mismatch", "InvalidAccessError"));
    }
    Ok(public_key)
}

/// The derived secret, cut to `length` bits when a length is given, with the spare bits of
/// its last byte cleared.
fn truncate_derived_bits(
    c: &mut Context<'_>,
    secret: Vec<u8>,
    length: Option<u32>,
) -> Result<Vec<u8>, RootedError> {
    match length {
        None => Ok(secret),
        Some(length) if length as usize > secret.len() * BITS_PER_BYTE as usize => Err(
            errors::dom(c, "derived bit length is too small", "OperationError"),
        ),
        Some(length) => {
            let mut bits = secret[..(length.div_ceil(BITS_PER_BYTE)) as usize].to_vec();
            let spare = length % BITS_PER_BYTE;
            if spare != 0 {
                if let Some(last) = bits.last_mut() {
                    *last &= u8::MAX << (BITS_PER_BYTE - spare);
                }
            }
            Ok(bits)
        }
    }
}

fn length_argument(c: &mut Context<'_>, value: RootId) -> Result<Option<u32>, RootedError> {
    if is_nullish(c, value) {
        return Ok(None);
    }
    Ok(Some(c.to_number(value)? as u32))
}

/// The key length a derived key algorithm needs (`get key length`).
fn key_length(c: &mut Context<'_>, normalized: &Normalized) -> Result<Option<u32>, RootedError> {
    match normalized.algorithm {
        kind if kind.is_aes() => {
            let length = number_member(c, normalized, "AesDerivedKeyParams", "length")? as u32;
            ensure(!AES_KEY_BITS.contains(&length), || invalid_aes_length(c))?;
            Ok(Some(length))
        }
        Algorithm::Hmac => {
            let hash = hash_member(c, normalized, "HmacImportParams")?;
            match optional_number_member(c, normalized, "length")? {
                Some(length) => Ok(Some(length as u32)),
                None => Ok(Some(hash.block_bits())),
            }
        }
        _ => Ok(None),
    }
}

pub(super) fn derive_key_body(c: &mut Context<'_>, call: Call, args: &[RootId]) -> Outcome {
    let algorithm_value = arg(c, args, 0);
    let (_, key, algorithm, _, usages) = call.crypto_key(c, args, Arg::Second)?;
    let derived_algorithm = argument(c, args, Arg::Third);
    let extractable = call.boolean(c, args, Arg::Fourth)?;
    let key_usages = call.usages(c, args, Arg::Fifth)?;
    let normalized = normalize(c, algorithm_value, Operation::DeriveBits)?;
    let derived = normalize(c, derived_algorithm, Operation::ImportKey)?;
    ensure(
        !supports(Operation::GetKeyLength, derived.algorithm),
        || unrecognized(c),
    )?;
    ensure(!usages.contains(&Usage::DeriveKey), || {
        errors::dom(
            c,
            "baseKey does not have deriveKey usage",
            "InvalidAccessError",
        )
    })?;
    let length = key_length(c, &derived)?;
    let bits = derive_bits(c, &normalized, &key, &algorithm, length)?;
    let undefined = c.undefined();
    import_key(
        c,
        KeyFormat::Raw,
        Some(bits),
        undefined,
        &derived,
        extractable,
        key_usages,
    )
}
