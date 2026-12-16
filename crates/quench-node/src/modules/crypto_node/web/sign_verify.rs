//! `sign` and `verify`: HMAC over the key's bytes, and the RSA and EC signature schemes over
//! the key's OpenSSL key.

use super::*;
use crate::modules::crypto_asymmetric_operations::SignatureOptions;

/// The digest and signature options of a signing algorithm over a key.
fn signature_settings(
    c: &mut Context<'_>,
    normalized: &Normalized,
    algorithm: &KeyAlgorithm,
) -> Result<(Option<Hash>, SignatureOptions), RootedError> {
    let mut options = SignatureOptions {
        padding: None,
        salt_length: None,
        ieee_p1363: false,
    };
    let hash = signature_hash(c, normalized, algorithm, &mut options)?;
    Ok((hash, options))
}

/// The digest of a signing algorithm over a key, which also sets the options its scheme takes.
fn signature_hash(
    c: &mut Context<'_>,
    normalized: &Normalized,
    algorithm: &KeyAlgorithm,
    options: &mut SignatureOptions,
) -> Result<Option<Hash>, RootedError> {
    Ok(match normalized.algorithm {
        Algorithm::Ecdsa => {
            options.ieee_p1363 = true;
            Some(hash_member(c, normalized, "EcdsaParams")?)
        }
        Algorithm::RsaPss => {
            options.padding = Some(openssl::rsa::Padding::PKCS1_PSS);
            options.salt_length =
                Some(number_member(c, normalized, "RsaPssParams", "saltLength")? as i32);
            algorithm.hash
        }
        Algorithm::RsassaPkcs1 => {
            options.padding = Some(openssl::rsa::Padding::PKCS1);
            algorithm.hash
        }
        Algorithm::RsaOaep
        | Algorithm::Ecdh
        | Algorithm::AesCtr
        | Algorithm::AesCbc
        | Algorithm::AesGcm
        | Algorithm::AesKw
        | Algorithm::Hmac
        | Algorithm::Ed25519
        | Algorithm::Ed448
        | Algorithm::X25519
        | Algorithm::X448
        | Algorithm::Pbkdf2
        | Algorithm::Hkdf => None,
    })
}

fn hmac(
    c: &mut Context<'_>,
    key: &Key,
    algorithm: &KeyAlgorithm,
    data: &[u8],
) -> Result<Vec<u8>, RootedError> {
    let hash = algorithm.hash.unwrap_or(Hash::Sha256);
    let digest = hash::digest_by_name(c, hash.openssl()).map_err(|_| operation_failed(c))?;
    digest
        .hmac(key.secret().unwrap_or_default(), data)
        .map_err(|_| operation_failed(c))
}

pub(super) fn sign_body(c: &mut Context<'_>, call: Call, args: &[RootId]) -> Outcome {
    let algorithm_value = arg(c, args, 0);
    let (_, key, algorithm, _, usages) = call.crypto_key(c, args, Arg::Second)?;
    let data = call.buffer_source(c, args, Arg::Third)?;
    let normalized = normalize(c, algorithm_value, Operation::Sign)?;
    usable(c, &usages, Usage::Sign, &normalized, &algorithm)?;
    let signature = if normalized.algorithm == Algorithm::Hmac {
        hmac(c, &key, &algorithm, &data)?
    } else {
        let (hash, options) = signature_settings(c, &normalized, &algorithm)?;
        let digest = match hash {
            Some(hash) => {
                Some(hash::digest_by_name(c, hash.openssl()).map_err(|_| operation_failed(c))?)
            }
            None => None,
        };
        let owned = key.asymmetric().ok_or_else(|| operation_failed(c))?;
        sign::sign_message(owned, digest.as_deref(), &data, &options)
            .map_err(|_| operation_failed(c))?
    };
    array_buffer(c, signature)
}

pub(super) fn verify_body(c: &mut Context<'_>, call: Call, args: &[RootId]) -> Outcome {
    let algorithm_value = arg(c, args, 0);
    let (_, key, algorithm, _, usages) = call.crypto_key(c, args, Arg::Second)?;
    let signature = call.buffer_source(c, args, Arg::Third)?;
    let data = call.buffer_source(c, args, Arg::Fourth)?;
    let normalized = normalize(c, algorithm_value, Operation::Verify)?;
    usable(c, &usages, Usage::Verify, &normalized, &algorithm)?;
    let verified = if normalized.algorithm == Algorithm::Hmac {
        let expected = hmac(c, &key, &algorithm, &data)?;
        expected.len() == signature.len() && openssl::memcmp::eq(&expected, &signature)
    } else {
        let (hash, options) = signature_settings(c, &normalized, &algorithm)?;
        let digest = match hash {
            Some(hash) => {
                Some(hash::digest_by_name(c, hash.openssl()).map_err(|_| operation_failed(c))?)
            }
            None => None,
        };
        let owned = key.asymmetric().ok_or_else(|| operation_failed(c))?;
        sign::verify_message(owned, digest.as_deref(), &data, &signature, &options).unwrap_or(false)
    };
    Ok(c.boolean(verified))
}
