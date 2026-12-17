//! Generating key pairs, and returning them as KeyObjects or encoded keys.

use super::encoding::encode_key;
use super::input::key_error;
use super::pair_request::{pair_encoding, pair_request, PairEncoding, PairRequest};
use super::{key_object, Key};
use crate::modules::crypto_asymmetric::{KeyError, OwnedKey};
use crate::modules::crypto_asymmetric_generate::{DhParameters, Generation, Pss};
use crate::modules::crypto_digest::Digest;
use crate::modules::crypto_node::errors::CryptoError;
use crate::modules::crypto_node::hash::digest_by_name;
use crate::modules::crypto_node::{
    callback_argument, complete, errors, object_argument, string_argument,
};
use crate::modules::js::{arg, is_undefined, put, Context, Outcome, THIRD_ARGUMENT};
use crate::modules::node_errors_shared_vm::ensure;
use quench_runtime::{RootId, RootedError};
use std::sync::Arc;

/// The key pair a validated request generates.
fn generate_pair(c: &mut Context<'_>, request: &PairRequest) -> Result<OwnedKey, RootedError> {
    let result = match request {
        PairRequest::Rsa {
            bits,
            exponent,
            pss,
        } => {
            let digests = pss_digests(c, pss)?;
            OwnedKey::generate(Generation::Rsa {
                bits: *bits,
                exponent: *exponent,
                pss: pss_parameters(pss, &digests),
            })
        }
        PairRequest::Dsa { bits, divisor_bits } => OwnedKey::generate(Generation::Dsa {
            bits: *bits,
            divisor_bits: *divisor_bits,
        }),
        PairRequest::Ec { curve, explicit } => {
            ensure(
                crate::modules::crypto_asymmetric_generate::curve_available(curve),
                || errors::throw(c, CryptoError::InvalidCurve),
            )?;
            OwnedKey::generate(Generation::Ec {
                curve,
                explicit: *explicit,
            })
        }
        PairRequest::Named(name) => OwnedKey::generate(Generation::Named(name)),
        PairRequest::Dh {
            group,
            prime,
            bits,
            generator,
        } => generate_dh(group, prime, bits, *generator),
    };
    result.map_err(|error| pair_error(c, request, error))
}

/// The PSS parameters of an RSA-PSS key: its salt length and the digests fetched for it.
fn pss_parameters<'a>(
    pss: &'a Option<(Option<String>, Option<String>, Option<u32>)>,
    digests: &'a Option<[Option<Arc<Digest>>; 2]>,
) -> Option<Pss<'a>> {
    match (pss, digests) {
        (Some((_, _, salt)), Some([digest, mgf1])) => Some(Pss {
            digest: digest.as_deref(),
            mgf1_digest: mgf1.as_deref(),
            salt_length: *salt,
        }),
        _ => None,
    }
}

/// The digests a PSS key names (`hashAlgorithm`, `mgf1HashAlgorithm`), fetched by name.
fn pss_digests(
    c: &mut Context<'_>,
    pss: &Option<(Option<String>, Option<String>, Option<u32>)>,
) -> Result<Option<[Option<Arc<Digest>>; 2]>, RootedError> {
    let Some((hash, mgf1, _)) = pss else {
        return Ok(None);
    };
    let mut fetched = [None, None];
    for (index, name) in [hash, mgf1].into_iter().enumerate() {
        if let Some(name) = name {
            let digest = digest_by_name(c, name)
                .map_err(|_| errors::throw(c, CryptoError::InvalidDigest(Some(name))))?;
            fetched[index] = Some(digest);
        }
    }
    Ok(Some(fetched))
}

/// A DH key pair, from a group name, a prime, or a prime length.
fn generate_dh(
    group: &Option<String>,
    prime: &Option<Vec<u8>>,
    bits: &Option<u32>,
    generator: u32,
) -> Result<OwnedKey, KeyError> {
    let params = match (group, prime, bits) {
        (Some(group), _, _) => DhParameters::Group(group),
        (_, Some(prime), _) => DhParameters::Prime(prime),
        (_, _, bits) => DhParameters::Bits(bits.unwrap_or_default()),
    };
    OwnedKey::generate(Generation::Dh { params, generator })
}

/// The error a failed generation raises: an unknown named DH group, else the key's error.
fn pair_error(c: &mut Context<'_>, request: &PairRequest, error: KeyError) -> RootedError {
    match error {
        KeyError::OpenSsl(stack)
            if matches!(request, PairRequest::Dh { group: Some(_), .. })
                && stack.errors().is_empty() =>
        {
            errors::throw(c, CryptoError::UnknownDhGroup)
        }
        error => key_error(c, error),
    }
}

/// Both halves of a generated pair, encoded as requested or as KeyObjects.
fn pair_values(
    c: &mut Context<'_>,
    key: OwnedKey,
    encoding: &PairEncoding,
) -> Result<[RootId; 2], RootedError> {
    let public = key.to_public().map_err(|error| key_error(c, error))?;
    let public = Arc::new(Key::Asymmetric(public));
    let private = Arc::new(Key::Asymmetric(key));
    let public = match &encoding.public {
        Some(encoding) => encode_key(c, &public, encoding)?,
        None => key_object(c, public)?,
    };
    let private = match &encoding.private {
        Some(encoding) => encode_key(c, &private, encoding)?,
        None => key_object(c, private)?,
    };
    Ok([public, private])
}

fn key_pair_inputs(
    c: &mut Context<'_>,
    key_type: RootId,
    options: RootId,
) -> Result<(PairRequest, PairEncoding), RootedError> {
    let key_type = string_argument(c, key_type, "type")?;
    let encoding = pair_encoding(c, &key_type, options)?;
    if !is_undefined(c, options) {
        object_argument(c, options, "options")?;
    }
    let request = pair_request(c, &key_type, options)?;
    Ok((request, encoding))
}

/// `crypto.generateKeyPairSync(type[, options])`.
pub(crate) fn generate_key_pair_sync(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (key_type, options) = (arg(c, args, 0), arg(c, args, 1));
    let (request, encoding) = key_pair_inputs(c, key_type, options)?;
    let key = generate_pair(c, &request)?;
    let [public, private] = pair_values(c, key, &encoding)?;
    let result = c.object_rooted()?;
    put(c, result, "publicKey", public)?;
    put(c, result, "privateKey", private)?;
    Ok(result)
}

/// `crypto.generateKeyPair(type[, options], callback)`.
pub(crate) fn generate_key_pair(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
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
    let (request, encoding) = key_pair_inputs(c, key_type, options)?;
    let result = generate_pair(c, &request)
        .and_then(|key| pair_values(c, key, &encoding))
        .map(Vec::from);
    complete(c, callback, result)
}
