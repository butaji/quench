//! Native RSA primitives called by unchanged internal/crypto/cipher.js policy.
use super::{
    crypto_asymmetric::{KeyKind, OwnedKey},
    crypto_asymmetric_operations::{RsaOperation, RsaOptions},
    crypto_asymmetric_shared_vm::native_key_type,
    crypto_digest::Digest,
};
use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{Attrs, Member, MethodData, install_members};
use crate::modules::js::{
    Context, EIGHTH_ARGUMENT, NINTH_ARGUMENT, SEVENTH_ARGUMENT, SIXTH_ARGUMENT, TENTH_ARGUMENT,
};
use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{Attrs, Member, MethodData, install_members};
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};
use quench_runtime::{RootId, RootedError};

const INPUT_ARG: usize = SIXTH_ARGUMENT;
const PADDING_ARG: usize = SEVENTH_ARGUMENT;
const DIGEST_ARG: usize = EIGHTH_ARGUMENT;
const LABEL_ARG: usize = NINTH_ARGUMENT;
const MGF1_DIGEST_ARG: usize = TENTH_ARGUMENT;
fn digest(c: &mut Context<'_>, arg: RootId) -> Result<Option<Digest>, RootedError> {
    let name = c.string_text(arg)?;
    name.map(|name| {
        Digest::from_sdk_name(&name).map_err(|_| {
            throw_plain_coded(
                c,
                ErrorClass::Error,
                crate::modules::codes::OSSL_EVP_INVALID_DIGEST,
                "Invalid digest used",
            )
        })
    })
    .transpose()
}
/// The key the arguments before `INPUT_ARG` describe, imported as `kind`.
fn operation_key(
    c: &mut Context<'_>,
    kind: KeyKind,
    args: &[RootId],
) -> Result<std::sync::Arc<OwnedKey>, RootedError> {
    let target = c.number(f64::from(native_key_type(kind)));
    let missing = c.undefined();
    let key_args = (0..INPUT_ARG).map(|n| args.get(n).copied().unwrap_or(missing));
    let input: Vec<RootId> = std::iter::once(target).chain(key_args).collect();
    super::crypto_asymmetric_shared_vm::import_input(c, kind, &input)
}

pub(crate) fn operation(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let operation = c.to_string(data)?;
    let private = matches!(operation.as_str(), "privateDecrypt" | "privateEncrypt");
    let kind = if private {
        KeyKind::Private
    } else {
        KeyKind::Public
    };
    let key = operation_key(c, kind, args)?;
    let missing = c.undefined();
    let arg = |n: usize| args.get(n).copied().unwrap_or(missing);
    let input = c
        .bytes_prefix_rooted(arg(INPUT_ARG), usize::MAX)
        .ok_or_else(|| RootedError::host("Native RSA input is not a BufferSource"))?;
    let padding = openssl::rsa::Padding::from_raw(c.to_number(arg(PADDING_ARG))? as i32);
    let md = digest(c, arg(DIGEST_ARG))?;
    let mgf1 = digest(c, arg(MGF1_DIGEST_ARG))?;
    let label = c.bytes_prefix_rooted(arg(LABEL_ARG), usize::MAX);
    let options = RsaOptions {
        padding,
        digest: md.as_ref(),
        mgf1_digest: mgf1.as_ref(),
        label: label.as_deref(),
    };
    let operation = rsa_operation(operation.as_str())?;
    let bytes = super::crypto_asymmetric_operations::rsa(&key, operation, &input, &options)
        .map_err(|error| rsa_failure(c, error))?;
    super::buffer_shared_vm::from_bytes(c, &bytes)
}

/// The RSA operation an SDK operation name selects.
fn rsa_operation(name: &str) -> Result<RsaOperation, RootedError> {
    match name {
        "publicEncrypt" => Ok(RsaOperation::PublicEncrypt),
        "privateDecrypt" => Ok(RsaOperation::PrivateDecrypt),
        "privateEncrypt" => Ok(RsaOperation::PrivateEncrypt),
        "publicDecrypt" => Ok(RsaOperation::PublicDecrypt),
        _ => Err(RootedError::host("Invalid native RSA operation")),
    }
}

/// The error a failed RSA operation throws: OpenSSL's stack, or a generic failure.
fn rsa_failure(c: &mut Context<'_>, error: super::crypto_asymmetric::KeyError) -> RootedError {
    match error {
        super::crypto_asymmetric::KeyError::OpenSsl(stack) => {
            super::crypto_error_shared_vm::decorated(c, stack)
        }
        super::crypto_asymmetric::KeyError::Unsupported(..)
        | super::crypto_asymmetric::KeyError::InvalidRawKey
        | super::crypto_asymmetric::KeyError::UnsupportedPrivatePkcs1
        | super::crypto_asymmetric::KeyError::InvalidCurve(..)
        | super::crypto_asymmetric::KeyError::UnsupportedJwkCurve(..)
        | super::crypto_asymmetric::KeyError::UnsupportedJwkAlgorithm
        | super::crypto_asymmetric::KeyError::UnsupportedJwkKeyType
        | super::crypto_asymmetric::KeyError::MissingKeySeed
        | super::crypto_asymmetric::KeyError::InvalidJwk
        | super::crypto_asymmetric::KeyError::MissingPassphrase => throw_plain_coded(
            c,
            ErrorClass::Error,
            crate::modules::codes::CRYPTO_OPERATION_FAILED,
            "RSA operation failed",
        ),
    }
}
pub(crate) fn install(c: &mut Context<'_>, binding: RootId) -> Result<(), RootedError> {
    let names = [
        "publicEncrypt",
        "publicDecrypt",
        "privateEncrypt",
        "privateDecrypt",
    ];
    let mut members = Vec::with_capacity(names.len());
    let mut captures = Vec::with_capacity(names.len());
    for (slot, name) in names.into_iter().enumerate() {
        captures.push(c.string_rooted(name));
        members.push(Member::method(
            name,
            marked_operation!("cryptoRsaNative"),
            MethodData::Capture(slot),
        ));
    }
    install_members(c, binding, &members, Attrs::ENUMERABLE, &captures)
}
