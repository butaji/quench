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

/// The JWK `alg` an imported key must declare when it declares one; `None` when any is
/// accepted.
fn expected_jwk_alg(algorithm: &KeyAlgorithm) -> Option<Vec<String>> {
    Some(match algorithm.algorithm {
        Algorithm::Ecdsa => vec![match algorithm.curve {
            Some("P-384") => "ES384".to_owned(),
            Some("P-521") => "ES512".to_owned(),
            _ => "ES256".to_owned(),
        }],
        Algorithm::Ed25519 | Algorithm::Ed448 => {
            vec![algorithm.algorithm.name().to_owned(), "EdDSA".to_owned()]
        }
        Algorithm::Ecdh
        | Algorithm::X25519
        | Algorithm::X448
        | Algorithm::Pbkdf2
        | Algorithm::Hkdf => return None,
        Algorithm::RsassaPkcs1
        | Algorithm::RsaPss
        | Algorithm::RsaOaep
        | Algorithm::AesCtr
        | Algorithm::AesCbc
        | Algorithm::AesGcm
        | Algorithm::AesKw
        | Algorithm::Hmac => vec![jwk_alg(algorithm)?],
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
    if algorithm.algorithm.is_aes() {
        let bits = algorithm.length.unwrap_or_default();
        return Some(format!("A{bits}{}", aes_jwk_mode(algorithm.algorithm)));
    }
    Some(match algorithm.algorithm {
        Algorithm::Hmac => format!("HS{suffix}"),
        Algorithm::RsassaPkcs1 => format!("RS{suffix}"),
        Algorithm::RsaPss => format!("PS{suffix}"),
        Algorithm::RsaOaep => rsa_oaep_jwk_alg(algorithm.hash, suffix),
        Algorithm::Ed25519 | Algorithm::Ed448 => algorithm.algorithm.name().to_owned(),
        Algorithm::Ecdsa
        | Algorithm::Ecdh
        | Algorithm::AesCtr
        | Algorithm::AesCbc
        | Algorithm::AesGcm
        | Algorithm::AesKw
        | Algorithm::X25519
        | Algorithm::X448
        | Algorithm::Pbkdf2
        | Algorithm::Hkdf => return None,
    })
}

/// The mode an AES algorithm's JWK `alg` names: `GCM`, `CBC`, `CTR`, or `KW` for AES-KW.
fn aes_jwk_mode(kind: Algorithm) -> &'static str {
    match kind {
        Algorithm::AesGcm => "GCM",
        Algorithm::AesCbc => "CBC",
        Algorithm::AesCtr => "CTR",
        Algorithm::RsassaPkcs1
        | Algorithm::RsaPss
        | Algorithm::RsaOaep
        | Algorithm::Ecdsa
        | Algorithm::Ecdh
        | Algorithm::AesKw
        | Algorithm::Hmac
        | Algorithm::Ed25519
        | Algorithm::Ed448
        | Algorithm::X25519
        | Algorithm::X448
        | Algorithm::Pbkdf2
        | Algorithm::Hkdf => "KW",
    }
}

/// RSA-OAEP's JWK `alg`: SHA-1 has its own name, the other digests are suffixed.
fn rsa_oaep_jwk_alg(hash: Option<Hash>, suffix: &str) -> String {
    if hash == Some(Hash::Sha1) {
        "RSA-OAEP".to_owned()
    } else {
        format!("RSA-OAEP-{suffix}")
    }
}
