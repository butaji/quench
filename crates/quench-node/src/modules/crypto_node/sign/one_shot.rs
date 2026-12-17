//! One-shot `crypto.sign()` and `crypto.verify()`: the whole message digested in one call.

use super::super::errors::{self, CryptoError};
use super::super::keys::{asymmetric_key, key_error, KeyUse};
use super::{asymmetric, signature_options};
use crate::modules::crypto_asymmetric::{KeyError, OwnedKey};
use crate::modules::crypto_asymmetric_operations::{self as operations, SignatureOptions};
use crate::modules::crypto_digest::Digest;
use crate::modules::crypto_node::{
    binary_like, buffer, callback_argument, complete, string_argument,
};
use crate::modules::js::{
    arg, is_nullish, is_undefined, Context, Outcome, FIFTH_ARGUMENT, FOURTH_ARGUMENT,
    THIRD_ARGUMENT,
};
use crate::modules::node_errors_shared_vm::ensure;
use openssl::md_ctx::MdCtx;
use quench_runtime::{RootId, RootedError};
use std::sync::Arc;

/// `EVP_DigestSign` over the whole message, with `digest` or the key's default.
pub(crate) fn sign_message(
    key: &OwnedKey,
    digest: Option<&Digest>,
    data: &[u8],
    options: &SignatureOptions,
) -> Result<Vec<u8>, KeyError> {
    let private = key
        .private_ref()
        .ok_or(KeyError::Unsupported("private key required"))?;
    let mut context = MdCtx::new()?;
    let pkey_context = context.digest_sign_init(digest.map(Digest::native_md), private)?;
    operations::apply_signature_options(pkey_context, private.id(), options)?;
    let mut signature = Vec::new();
    context.digest_sign_to_vec(data, &mut signature)?;
    if options.ieee_p1363 {
        operations::to_p1363(private, &signature)
    } else {
        Ok(signature)
    }
}

/// `EVP_DigestVerify` over the whole message.
pub(crate) fn verify_message(
    key: &OwnedKey,
    digest: Option<&Digest>,
    data: &[u8],
    signature: &[u8],
    options: &SignatureOptions,
) -> Result<bool, KeyError> {
    let public = key.public_ref();
    let converted;
    let signature = if options.ieee_p1363 {
        match operations::from_p1363(public, signature)? {
            Some(value) => {
                converted = value;
                &converted
            }
            None => return Ok(false),
        }
    } else {
        signature
    };
    let mut context = MdCtx::new()?;
    let pkey_context = context.digest_verify_init(digest.map(Digest::native_md), public)?;
    operations::apply_signature_options(pkey_context, public.id(), options)?;
    Ok(context.digest_verify(data, signature).unwrap_or(false))
}

struct OneShot {
    digest: Option<Arc<Digest>>,
    data: Vec<u8>,
    key: OwnedKey,
    options: SignatureOptions,
}

fn one_shot(
    c: &mut Context<'_>,
    algorithm: RootId,
    data: RootId,
    key: RootId,
    key_use: KeyUse,
    callback: RootId,
) -> Result<OneShot, RootedError> {
    let name = if is_nullish(c, algorithm) {
        None
    } else {
        Some(string_argument(c, algorithm, "algorithm")?)
    };
    if !is_undefined(c, callback) {
        callback_argument(c, callback, "callback")?;
    }
    let undefined = c.undefined();
    let data = binary_like(c, data, "data", undefined)?;
    ensure(c.truthy_rooted(key)?, || {
        errors::throw(c, CryptoError::SignKeyRequired)
    })?;
    let options = signature_options(c, key)?;
    let key = asymmetric_key(c, key, key_use)?;
    let key = asymmetric(c, &key)?;
    let digest = match name {
        Some(name) => Some(
            Digest::from_sdk_name(&name)
                .map(Arc::new)
                .map_err(|_| errors::throw(c, CryptoError::InvalidDigest(Some(&name))))?,
        ),
        None => None,
    };
    Ok(OneShot {
        digest,
        data,
        key,
        options,
    })
}

/// `crypto.sign(algorithm, data, key[, callback])`.
pub(crate) fn sign_one_shot(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (algorithm, data, key, callback) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
        arg(c, args, FOURTH_ARGUMENT),
    );
    let request = one_shot(c, algorithm, data, key, KeyUse::ConsumePrivate, callback)?;
    let signature = sign_message(
        &request.key,
        request.digest.as_deref(),
        &request.data,
        &request.options,
    );
    let result = signature
        .map_err(|error| key_error(c, error))
        .and_then(|signature| buffer(c, signature));
    if is_undefined(c, callback) {
        return result;
    }
    let result = result.map(|signature| vec![signature]);
    complete(c, callback, result)
}

/// `crypto.verify(algorithm, data, key, signature[, callback])`.
pub(crate) fn verify_one_shot(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (algorithm, data, key, signature, callback) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
        arg(c, args, FOURTH_ARGUMENT),
        arg(c, args, FIFTH_ARGUMENT),
    );
    let request = one_shot(c, algorithm, data, key, KeyUse::ConsumePublic, callback)?;
    let undefined = c.undefined();
    let signature = binary_like(c, signature, "signature", undefined)?;
    let verified = verify_message(
        &request.key,
        request.digest.as_deref(),
        &request.data,
        &signature,
        &request.options,
    );
    let result = verified
        .map_err(|error| key_error(c, error))
        .map(|verified| c.boolean(verified));
    if is_undefined(c, callback) {
        return result;
    }
    let result = result.map(|verified| vec![verified]);
    complete(c, callback, result)
}
