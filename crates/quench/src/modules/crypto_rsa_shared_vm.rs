//! Native RSA primitives called by unchanged internal/crypto/cipher.js policy.
use super::{
    crypto_asymmetric::KeyKind,
    crypto_asymmetric_operations::{RsaOperation, RsaOptions},
    crypto_digest::Digest,
};
use crate::modules::js::Context;
use crate::modules::node_errors_shared_vm::{Plain, throw_plain_coded};
use quench_runtime::{RootId, RootedError};
fn digest(c: &mut Context<'_>, arg: RootId) -> Result<Option<Digest>, RootedError> {
    let name = c.string_text(arg)?;
    name.map(|name| {
        Digest::from_sdk_name(&name).map_err(|_| {
            throw_plain_coded(
                c,
                Plain::Error,
                crate::modules::codes::OSSL_EVP_INVALID_DIGEST,
                "Invalid digest used",
            )
        })
    })
    .transpose()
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
    let missing = c.undefined();
    let arg = |n: usize| args.get(n).copied().unwrap_or(missing);
    let target = c.number(if private { 2.0 } else { 1.0 });
    let input = [target, arg(0), arg(1), arg(2), arg(3), arg(4)];
    let key = super::crypto_asymmetric_shared_vm::import_input(c, kind, &input)?;
    let input = c
        .bytes_prefix_rooted(arg(5), usize::MAX)
        .ok_or_else(|| RootedError::host("Native RSA input is not a BufferSource"))?;
    let padding = openssl::rsa::Padding::from_raw(c.to_number(arg(6))? as i32);
    let md = digest(c, arg(7))?;
    let mgf1 = digest(c, arg(9))?;
    let label = c.bytes_prefix_rooted(arg(8), usize::MAX);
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
        _ => throw_plain_coded(
            c,
            Plain::Error,
            crate::modules::codes::CRYPTO_OPERATION_FAILED,
            "RSA operation failed",
        ),
    }
}
pub(crate) fn install(c: &mut Context<'_>, binding: RootId) -> Result<(), RootedError> {
    for name in [
        "publicEncrypt",
        "publicDecrypt",
        "privateEncrypt",
        "privateDecrypt",
    ] {
        let data = c.string_rooted(name);
        let function =
            c.host_function_with_data(crate::host::shared_vm::operation!("cryptoRsaNative"), data)?;
        let property = c.string_rooted("name");
        c.define_data_property_rooted(function, property, data, false, false, true)?;
        let property = c.string_rooted(name);
        c.define_data_property_rooted(binding, property, function, true, true, true)?;
    }
    Ok(())
}
