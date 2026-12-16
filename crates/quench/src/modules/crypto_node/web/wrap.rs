//! `wrapKey` and `unwrapKey`: a key's exported form, encrypted under a wrapping key, and back.

use super::*;
use crate::modules::node_errors_shared_vm::ensure;

pub(super) fn wrap_key_body(c: &mut Context<'_>, call: Call, args: &[RootId]) -> Outcome {
    let format = call.format(c, args, Arg::First)?;
    let (_, key, algorithm, extractable, usages) = call.crypto_key(c, args, Arg::Second)?;
    let (_, wrapping, wrapping_algorithm, _, wrapping_usages) =
        call.crypto_key(c, args, Arg::Third)?;
    let wrap_algorithm = argument(c, args, Arg::Fourth);
    let normalized = normalize(c, wrap_algorithm, Operation::WrapKey)?;
    cipher_usable(
        c,
        &wrapping_usages,
        Usage::WrapKey,
        &normalized,
        &wrapping_algorithm,
    )?;
    ensure(!extractable, || {
        errors::dom(c, "key is not extractable", "InvalidAccessException")
    })?;
    let bytes = if format == KeyFormat::Jwk {
        let jwk = export_key(c, format, &key, &algorithm, &usages)?;
        let text = c.stringify_json_rooted(jwk)?;
        let text = c.to_string(text)?;
        text.into_bytes()
    } else {
        export_bytes(c, format, &key, &algorithm)?
    };
    let output = cipher_operation(
        c,
        &normalized,
        &wrapping,
        &wrapping_algorithm,
        &bytes,
        false,
    )?;
    array_buffer(c, output)
}

pub(super) fn unwrap_key_body(c: &mut Context<'_>, call: Call, args: &[RootId]) -> Outcome {
    let format = call.format(c, args, Arg::First)?;
    let wrapped = call.buffer_source(c, args, Arg::Second)?;
    let (_, unwrapping, unwrapping_algorithm, _, unwrapping_usages) =
        call.crypto_key(c, args, Arg::Third)?;
    let unwrap_algorithm = argument(c, args, Arg::Fourth);
    let key_algorithm = argument(c, args, Arg::Fifth);
    let extractable = call.boolean(c, args, Arg::Sixth)?;
    let usages = call.usages(c, args, Arg::Seventh)?;
    let normalized = normalize(c, unwrap_algorithm, Operation::UnwrapKey)?;
    let imported = normalize(c, key_algorithm, Operation::ImportKey)?;
    cipher_usable(
        c,
        &unwrapping_usages,
        Usage::UnwrapKey,
        &normalized,
        &unwrapping_algorithm,
    )?;
    let bytes = cipher_operation(
        c,
        &normalized,
        &unwrapping,
        &unwrapping_algorithm,
        &wrapped,
        true,
    )?;
    import_unwrapped(c, format, bytes, &imported, extractable, usages)
}

/// The key an unwrapped blob holds: a JSON JWK for `jwk`, the raw bytes otherwise.
fn import_unwrapped(
    c: &mut Context<'_>,
    format: KeyFormat,
    bytes: Vec<u8>,
    imported: &Normalized,
    extractable: bool,
    usages: Vec<Usage>,
) -> Outcome {
    if format == KeyFormat::Jwk {
        let jwk = c
            .parse_json_rooted(&String::from_utf8_lossy(&bytes))
            .map_err(|_| data_error(c, "Invalid JWK"))?;
        return import_key(c, format, None, jwk, imported, extractable, usages);
    }
    let undefined = c.undefined();
    import_key(
        c,
        format,
        Some(bytes),
        undefined,
        imported,
        extractable,
        usages,
    )
}
