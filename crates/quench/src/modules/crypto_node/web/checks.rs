//! The checks WebCrypto operations share: the DOMException each failure raises, and whether
//! a key's usages and algorithm allow the operation.

use super::*;

pub(super) fn operation_failed(c: &mut Context<'_>) -> RootedError {
    errors::dom(
        c,
        "The operation failed for an operation-specific reason",
        "OperationError",
    )
}

pub(super) fn data_error(c: &mut Context<'_>, message: &str) -> RootedError {
    errors::dom(c, message, "DataError")
}

pub(super) fn invalid_aes_length(c: &mut Context<'_>) -> RootedError {
    errors::dom(
        c,
        "AES key length must be 128, 192, or 256 bits",
        "OperationError",
    )
}

/// The usages a new key may have: a subset of `allowed`.
pub(super) fn check_usages(
    c: &mut Context<'_>,
    algorithm: Algorithm,
    usages: &[Usage],
    allowed: &[Usage],
) -> Result<(), RootedError> {
    if usages.iter().any(|usage| !allowed.contains(usage)) {
        let message = format!("Unsupported key usage for {} key", article_name(algorithm));
        return Err(errors::dom(c, &message, "SyntaxError"));
    }
    Ok(())
}

/// "an HMAC", "an AES", "a ECDSA": how Node names a key family in usage errors.
fn article_name(algorithm: Algorithm) -> String {
    match algorithm {
        Algorithm::Hmac => "an HMAC".to_owned(),
        algorithm if algorithm.is_aes() => "an AES".to_owned(),
        Algorithm::RsaOaep | Algorithm::RsaPss | Algorithm::RsassaPkcs1 => "an RSA".to_owned(),
        algorithm => format!("a {}", algorithm.name()),
    }
}

pub(super) fn filter_usages(usages: &[Usage], allowed: &[Usage]) -> Vec<Usage> {
    usages
        .iter()
        .copied()
        .filter(|usage| allowed.contains(usage))
        .collect()
}

/// A signing or verifying key: it must carry `usage` and the operation's algorithm.
pub(super) fn usable(
    c: &mut Context<'_>,
    usages: &[Usage],
    usage: Usage,
    normalized: &Normalized,
    algorithm: &KeyAlgorithm,
) -> Result<(), RootedError> {
    if !usages.contains(&usage) || normalized.algorithm != algorithm.algorithm {
        let message = format!("Unable to use this key to {}", usage.name());
        return Err(errors::dom(c, &message, "InvalidAccessError"));
    }
    Ok(())
}

/// An encrypting, decrypting, wrapping or unwrapping key: it must carry `usage` and the
/// operation's algorithm.
pub(super) fn cipher_usable(
    c: &mut Context<'_>,
    usages: &[Usage],
    usage: Usage,
    normalized: &Normalized,
    algorithm: &KeyAlgorithm,
) -> Result<(), RootedError> {
    if normalized.algorithm != algorithm.algorithm || !usages.contains(&usage) {
        return Err(errors::dom(
            c,
            "The requested operation is not valid for the provided key",
            "InvalidAccessError",
        ));
    }
    Ok(())
}
