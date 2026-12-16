//! `exportKey`: the raw, SPKI, PKCS#8 and JWK forms of an extractable key.

use super::*;
use crate::modules::node_errors_shared_vm::ensure;

pub(super) fn export_key_body(c: &mut Context<'_>, call: Call, args: &[RootId]) -> Outcome {
    let format = call.format(c, args, Arg::First)?;
    let (_, key, algorithm, extractable, usages) = call.crypto_key(c, args, Arg::Second)?;
    ensure(!extractable, || {
        errors::dom(c, "key is not extractable", "InvalidAccessException")
    })?;
    export_key(c, format, &key, &algorithm, &usages)
}

pub(super) fn export_bytes(
    c: &mut Context<'_>,
    format: KeyFormat,
    key: &Key,
    algorithm: &KeyAlgorithm,
) -> Result<Vec<u8>, RootedError> {
    match (format, key) {
        (KeyFormat::Raw, Key::Secret(bytes)) => Ok(bytes.to_vec()),
        (KeyFormat::Raw, Key::Asymmetric(owned))
            if owned.kind() == KeyKind::Public
                && (algorithm.algorithm.is_ec() || algorithm.algorithm.is_okp()) =>
        {
            owned
                .raw_public(false)
                .map_err(|error| keys::key_error(c, error))
        }
        (KeyFormat::Spki, Key::Asymmetric(owned)) if owned.kind() == KeyKind::Public => owned
            .export(Format::Der, Encoding::Spki, None, None)
            .map_err(|error| keys::key_error(c, error)),
        (KeyFormat::Pkcs8, Key::Asymmetric(owned)) if owned.kind() == KeyKind::Private => owned
            .export(Format::Der, Encoding::Pkcs8, None, None)
            .map_err(|error| keys::key_error(c, error)),
        _ => Err(unsupported_export(c, algorithm, key, format)),
    }
}

/// The NotSupportedError for a key that its format cannot export.
fn unsupported_export(
    c: &mut Context<'_>,
    algorithm: &KeyAlgorithm,
    key: &Key,
    format: KeyFormat,
) -> RootedError {
    let message = format!(
        "Unable to export {} {} key using {} format",
        algorithm.algorithm.name(),
        key.type_name(),
        format_name(format)
    );
    errors::dom(c, &message, "NotSupportedError")
}

pub(super) fn export_key(
    c: &mut Context<'_>,
    format: KeyFormat,
    key: &Key,
    algorithm: &KeyAlgorithm,
    usages: &[Usage],
) -> Outcome {
    if format != KeyFormat::Jwk {
        let bytes = export_bytes(c, format, key, algorithm)?;
        return array_buffer(c, bytes);
    }
    let fields = keys::export_jwk(c, key)?;
    let result = c.object_rooted()?;
    let names: Vec<String> = usages.iter().map(|usage| usage.name().to_owned()).collect();
    let key_ops = string_array(c, &names)?;
    put(c, result, "key_ops", key_ops)?;
    let ext = c.boolean(true);
    put(c, result, "ext", ext)?;
    if let Some(alg) = jwk_alg(algorithm) {
        let alg = c.string_rooted(&alg);
        put(c, result, "alg", alg)?;
    }
    for name in c.enumerable_own_keys_rooted(fields, false, false)? {
        let value = c.get_property_rooted(fields, name)?;
        c.set_property_rooted(result, name, value, result)?;
    }
    if algorithm.algorithm.is_ec() {
        if let Some(curve) = algorithm.curve {
            let curve = c.string_rooted(curve);
            put(c, result, "crv", curve)?;
        }
    }
    Ok(result)
}
