//! WebCrypto algorithm normalization: an `AlgorithmIdentifier` becomes the algorithm it
//! names for one operation, and the dictionary members each algorithm reads from it.

use super::*;

/// The operations an algorithm is normalized for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Operation {
    GenerateKey,
    Sign,
    Verify,
    ImportKey,
    Encrypt,
    Decrypt,
    DeriveBits,
    GetKeyLength,
    WrapKey,
    UnwrapKey,
}

// HAND-WRITTEN [dispatches per opcode or row]
// Why: matches each crypto operation against algorithm names by hand to decide which algorithms it supports.
// Delete by: a support query on the staged crypto row in staged/ should answer it, so the module stops keeping its own table.
pub(super) fn supports(operation: Operation, algorithm: Algorithm) -> bool {
    use Algorithm::*;
    match operation {
        Operation::GenerateKey => !matches!(algorithm, Pbkdf2 | Hkdf),
        Operation::Sign | Operation::Verify => matches!(
            algorithm,
            RsassaPkcs1 | RsaPss | Ecdsa | Hmac | Ed25519 | Ed448
        ),
        Operation::ImportKey => true,
        Operation::Encrypt | Operation::Decrypt => {
            matches!(algorithm, RsaOaep | AesCtr | AesCbc | AesGcm)
        }
        Operation::DeriveBits => matches!(algorithm, Ecdh | X25519 | X448 | Hkdf | Pbkdf2),
        Operation::GetKeyLength => matches!(
            algorithm,
            AesCtr | AesCbc | AesGcm | AesKw | Hmac | Hkdf | Pbkdf2
        ),
        Operation::WrapKey | Operation::UnwrapKey => {
            matches!(algorithm, RsaOaep | AesCtr | AesCbc | AesGcm | AesKw)
        }
    }
}

/// A normalized algorithm: its identity and the dictionary it was given.
pub(super) struct Normalized {
    pub(super) algorithm: Algorithm,
    pub(super) dictionary: RootId,
}

pub(super) fn unrecognized(c: &mut Context<'_>) -> RootedError {
    errors::dom(c, "Unrecognized algorithm name", "NotSupportedError")
}

fn missing_member(c: &mut Context<'_>, dictionary: &str, member: &str) -> RootedError {
    let message = format!(
        "Failed to normalize algorithm: passed algorithm can not be converted to '{dictionary}' because '{member}' is required in '{dictionary}'."
    );
    errors::throw(c, CryptoError::MissingOptionMessage(message))
}

/// The algorithm's name: the string itself, or the dictionary's required `name`.
fn algorithm_name(c: &mut Context<'_>, value: RootId) -> Result<(String, RootId), RootedError> {
    if is_string(c, value) {
        let name = c.to_string(value)?;
        let dictionary = c.object_rooted()?;
        put(c, dictionary, "name", value)?;
        return Ok((name, dictionary));
    }
    if !c.is_object_rooted(value)? {
        return Err(unrecognized(c));
    }
    let name = get(c, value, "name")?;
    if is_undefined(c, name) {
        return Err(missing_member(c, "Algorithm", "name"));
    }
    Ok((c.to_string(name)?, value))
}

pub(super) fn normalize(
    c: &mut Context<'_>,
    value: RootId,
    operation: Operation,
) -> Result<Normalized, RootedError> {
    let (name, dictionary) = algorithm_name(c, value)?;
    match Algorithm::by_name(&name).filter(|algorithm| supports(operation, *algorithm)) {
        Some(algorithm) => {
            if EXPERIMENTAL_ALGORITHMS.contains(&algorithm) {
                warn_experimental(c, algorithm)?;
            }
            Ok(Normalized {
                algorithm,
                dictionary,
            })
        }
        None => Err(unrecognized(c)),
    }
}

/// The algorithms Node marks experimental, each warned about once.
const EXPERIMENTAL_ALGORITHMS: [Algorithm; 2] = [Algorithm::Ed448, Algorithm::X448];

fn warn_experimental(c: &mut Context<'_>, algorithm: Algorithm) -> Result<(), RootedError> {
    let shared = node_state(c);
    if shared
        .borrow()
        .crypto
        .experimental_warned
        .contains(&algorithm)
    {
        return Ok(());
    }
    shared
        .borrow_mut()
        .crypto
        .experimental_warned
        .push(algorithm);
    let process = shared
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))?;
    let message = format!(
        "The {} Web Crypto API algorithm is an experimental feature and might change at any time",
        algorithm.name()
    );
    let message = c.string_rooted(&message);
    let kind = c.string_rooted("ExperimentalWarning");
    call_method(c, process, "emitWarning", &[message, kind])?;
    Ok(())
}

pub(super) fn normalize_hash(c: &mut Context<'_>, value: RootId) -> Result<Hash, RootedError> {
    let (name, _) = algorithm_name(c, value)?;
    Hash::by_name(&name).ok_or_else(|| unrecognized(c))
}

/// A required dictionary member.
pub(super) fn member(
    c: &mut Context<'_>,
    normalized: &Normalized,
    dictionary: &str,
    name: &str,
) -> Outcome {
    let value = get(c, normalized.dictionary, name)?;
    if is_undefined(c, value) {
        return Err(missing_member(c, dictionary, name));
    }
    Ok(value)
}

pub(super) fn hash_member(
    c: &mut Context<'_>,
    normalized: &Normalized,
    dictionary: &str,
) -> Result<Hash, RootedError> {
    let value = member(c, normalized, dictionary, "hash")?;
    normalize_hash(c, value)
}

pub(super) fn bytes_member(
    c: &mut Context<'_>,
    normalized: &Normalized,
    dictionary: &str,
    name: &str,
) -> Result<Vec<u8>, RootedError> {
    let value = member(c, normalized, dictionary, name)?;
    match buffer_bytes(c, value) {
        Some(bytes) => Ok(bytes),
        None => {
            let message = format!(
                "Failed to normalize algorithm: {name} is not instance of ArrayBuffer, Buffer, TypedArray, or DataView."
            );
            Err(errors::throw(
                c,
                CryptoError::InvalidArgTypeMessage(message),
            ))
        }
    }
}

pub(super) fn optional_bytes_member(
    c: &mut Context<'_>,
    normalized: &Normalized,
    dictionary: &str,
    name: &str,
) -> Result<Option<Vec<u8>>, RootedError> {
    let value = get(c, normalized.dictionary, name)?;
    if is_undefined(c, value) {
        return Ok(None);
    }
    bytes_member(c, normalized, dictionary, name).map(Some)
}

pub(super) fn number_member(
    c: &mut Context<'_>,
    normalized: &Normalized,
    dictionary: &str,
    name: &str,
) -> Result<f64, RootedError> {
    let value = member(c, normalized, dictionary, name)?;
    c.to_number(value)
}

pub(super) fn optional_number_member(
    c: &mut Context<'_>,
    normalized: &Normalized,
    name: &str,
) -> Result<Option<f64>, RootedError> {
    let value = get(c, normalized.dictionary, name)?;
    if is_undefined(c, value) {
        return Ok(None);
    }
    c.to_number(value).map(Some)
}

pub(super) fn curve_member(
    c: &mut Context<'_>,
    normalized: &Normalized,
    dictionary: &str,
) -> Result<&'static str, RootedError> {
    let value = member(c, normalized, dictionary, "namedCurve")?;
    let name = c.to_string(value)?;
    match CURVES.iter().find(|(web, _)| *web == name) {
        Some((web, _)) => Ok(web),
        None => Err(errors::dom(
            c,
            "Unrecognized namedCurve",
            "NotSupportedError",
        )),
    }
}

pub(super) fn openssl_curve(curve: &str) -> &'static str {
    CURVES
        .iter()
        .find(|(web, _)| *web == curve)
        .map(|(_, openssl)| *openssl)
        .unwrap_or_default()
}

pub(super) fn web_curve(openssl: &str) -> Option<&'static str> {
    CURVES
        .iter()
        .find(|(_, name)| *name == openssl)
        .map(|(web, _)| *web)
}
