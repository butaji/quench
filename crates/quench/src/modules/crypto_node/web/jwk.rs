//! JSON Web Key members: the checks an imported JWK must pass against the requested
//! algorithm, and the `alg` an exported key declares.

use super::*;

/// The JWK `use` an algorithm's keys declare.
fn jwk_use(algorithm: Algorithm) -> &'static str {
    match algorithm {
        Algorithm::RsaOaep | Algorithm::Ecdh | Algorithm::X25519 | Algorithm::X448 => "enc",
        algorithm if algorithm.is_aes() => "enc",
        _ => "sig",
    }
}

/// How an algorithm's JWK `alg` is spelled; the one place every algorithm is classified.
enum JwkName {
    /// `A<bits><mode>`
    Aes(&'static str),
    /// `HS<digest>`
    Hmac,
    /// `RS<digest>`
    RsassaPkcs1,
    /// `PS<digest>`
    RsaPss,
    /// `RSA-OAEP`, or `RSA-OAEP-<digest>`
    RsaOaep,
    /// The algorithm's own name.
    Named,
    /// `ES<curve>`
    Ecdsa,
    /// Named by no JWK `alg`.
    Unnamed,
}

fn jwk_name(algorithm: Algorithm) -> JwkName {
    match algorithm {
        Algorithm::AesCtr | Algorithm::AesCbc | Algorithm::AesGcm | Algorithm::AesKw => {
            JwkName::Aes(aes_mode(algorithm))
        }
        Algorithm::Hmac => JwkName::Hmac,
        Algorithm::RsassaPkcs1 => JwkName::RsassaPkcs1,
        Algorithm::RsaPss => JwkName::RsaPss,
        Algorithm::RsaOaep => JwkName::RsaOaep,
        Algorithm::Ecdsa => JwkName::Ecdsa,
        Algorithm::Ed25519 | Algorithm::Ed448 => JwkName::Named,
        Algorithm::Ecdh
        | Algorithm::X25519
        | Algorithm::X448
        | Algorithm::Pbkdf2
        | Algorithm::Hkdf => JwkName::Unnamed,
    }
}

/// The mode an AES algorithm's JWK name carries: `CTR`, `CBC`, `GCM` or `KW`.
fn aes_mode(algorithm: Algorithm) -> &'static str {
    match algorithm {
        Algorithm::AesCtr => "CTR",
        Algorithm::AesCbc => "CBC",
        Algorithm::AesGcm => "GCM",
        Algorithm::AesKw => "KW",
        _ => unreachable!("aes_mode takes only the AES algorithms"),
    }
}

/// The JWK `alg` an imported key must declare when it declares one; `None` when any is
/// accepted.
fn expected_jwk_alg(algorithm: &KeyAlgorithm) -> Option<Vec<String>> {
    Some(match jwk_name(algorithm.algorithm) {
        JwkName::Ecdsa => vec![match algorithm.curve {
            Some("P-384") => "ES384".to_owned(),
            Some("P-521") => "ES512".to_owned(),
            _ => "ES256".to_owned(),
        }],
        JwkName::Named => vec![algorithm.algorithm.name().to_owned(), "EdDSA".to_owned()],
        JwkName::Unnamed => return None,
        JwkName::Aes(_)
        | JwkName::Hmac
        | JwkName::RsassaPkcs1
        | JwkName::RsaPss
        | JwkName::RsaOaep => vec![jwk_alg(algorithm)?],
    })
}

/// The JWK members every import checks: `use`, `key_ops`, `ext` and `alg`.
pub(super) fn check_jwk(
    c: &mut Context<'_>,
    jwk: RootId,
    algorithm: &KeyAlgorithm,
    extractable: bool,
    usages: &[Usage],
) -> Result<(), RootedError> {
    check_jwk_use(c, jwk, algorithm.algorithm)?;
    check_jwk_key_ops(c, jwk, usages)?;
    check_jwk_ext(c, jwk, extractable)?;
    check_jwk_alg(c, jwk, algorithm)
}

fn check_jwk_use(
    c: &mut Context<'_>,
    jwk: RootId,
    algorithm: Algorithm,
) -> Result<(), RootedError> {
    let declared_use = get(c, jwk, "use")?;
    if !is_undefined(c, declared_use)
        && c.string_text(declared_use)?.as_deref() != Some(jwk_use(algorithm))
    {
        return Err(data_error(c, "Invalid JWK \"use\" Parameter"));
    }
    Ok(())
}

/// `key_ops` must list each operation once, and cover every usage of the key.
fn check_jwk_key_ops(
    c: &mut Context<'_>,
    jwk: RootId,
    usages: &[Usage],
) -> Result<(), RootedError> {
    let operations = get(c, jwk, "key_ops")?;
    if is_undefined(c, operations) {
        return Ok(());
    }
    let mut declared = Vec::new();
    for operation in c.array_like_values_rooted(operations)? {
        let operation = c.to_string(operation)?;
        if declared.contains(&operation) {
            return Err(data_error(c, "Duplicate key operation"));
        }
        declared.push(operation);
    }
    if usages
        .iter()
        .any(|usage| !declared.iter().any(|operation| operation == usage.name()))
    {
        return Err(data_error(c, "Key operations and usage mismatch"));
    }
    Ok(())
}

fn check_jwk_ext(c: &mut Context<'_>, jwk: RootId, extractable: bool) -> Result<(), RootedError> {
    let ext = get(c, jwk, "ext")?;
    if !is_undefined(c, ext) && !c.truthy_rooted(ext)? && extractable {
        return Err(data_error(
            c,
            "JWK \"ext\" Parameter and extractable mismatch",
        ));
    }
    Ok(())
}

fn check_jwk_alg(
    c: &mut Context<'_>,
    jwk: RootId,
    algorithm: &KeyAlgorithm,
) -> Result<(), RootedError> {
    let alg = get(c, jwk, "alg")?;
    if is_undefined(c, alg) {
        return Ok(());
    }
    let Some(expected) = expected_jwk_alg(algorithm) else {
        return Ok(());
    };
    let alg = c.to_string(alg)?;
    if !expected.contains(&alg) {
        return Err(data_error(
            c,
            "JWK \"alg\" does not match the requested algorithm",
        ));
    }
    Ok(())
}

/// The JWK `alg` a key's algorithm implies.
pub(super) fn jwk_alg(algorithm: &KeyAlgorithm) -> Option<String> {
    let suffix = algorithm.hash.map(Hash::jwk_suffix).unwrap_or_default();
    Some(match jwk_name(algorithm.algorithm) {
        JwkName::Aes(mode) => format!("A{}{mode}", algorithm.length.unwrap_or_default()),
        JwkName::Hmac => format!("HS{suffix}"),
        JwkName::RsassaPkcs1 => format!("RS{suffix}"),
        JwkName::RsaPss => format!("PS{suffix}"),
        JwkName::RsaOaep => rsa_oaep_jwk_alg(algorithm.hash, suffix),
        JwkName::Named => algorithm.algorithm.name().to_owned(),
        JwkName::Ecdsa | JwkName::Unnamed => return None,
    })
}

/// RSA-OAEP's JWK `alg`: SHA-1 has its own name, the other digests are suffixed.
fn rsa_oaep_jwk_alg(hash: Option<Hash>, suffix: &str) -> String {
    if hash == Some(Hash::Sha1) {
        "RSA-OAEP".to_owned()
    } else {
        format!("RSA-OAEP-{suffix}")
    }
}
