//! `importKey` and `KeyObject.toCryptoKey`: each key format's material, checked against the
//! algorithm it is imported for.

use super::*;
use crate::modules::node_errors_shared_vm::ensure;

/// What an import produced: the key and its algorithm.
pub(super) struct Imported {
    pub(super) key: Arc<Key>,
    pub(super) algorithm: KeyAlgorithm,
}

pub(super) fn import_key_body(c: &mut Context<'_>, call: Call, args: &[RootId]) -> Outcome {
    let format = call.format(c, args, Arg::First)?;
    let key_data = arg(c, args, 1);
    let data = if format == KeyFormat::Jwk {
        if !c.is_object_rooted(key_data)? {
            let message = format!(
                "{}: 2nd argument can not be converted to a dictionary",
                call.prefix()
            );
            return Err(errors::throw(
                c,
                CryptoError::InvalidArgTypeMessage(message),
            ));
        }
        None
    } else {
        Some(call.buffer_source(c, args, Arg::Second)?)
    };
    let algorithm = argument(c, args, Arg::Third);
    let extractable = call.boolean(c, args, Arg::Fourth)?;
    let usages = call.usages(c, args, Arg::Fifth)?;
    let normalized = normalize(c, algorithm, Operation::ImportKey)?;
    import_key(c, format, data, key_data, &normalized, extractable, usages)
}

/// A key of `normalized`'s algorithm from `format` material: `data` for the binary formats,
/// `jwk` for JWK.
pub(super) fn import_key(
    c: &mut Context<'_>,
    format: KeyFormat,
    data: Option<Vec<u8>>,
    jwk: RootId,
    normalized: &Normalized,
    extractable: bool,
    usages: Vec<Usage>,
) -> Outcome {
    let kind = normalized.algorithm;
    let (public_usages, private_usages) = kind.usages();
    let imported = match kind {
        Algorithm::Hmac => import_hmac(c, format, data, jwk, normalized, &usages, public_usages)?,
        kind if kind.is_aes() => import_aes(c, format, data, jwk, kind, &usages, public_usages)?,
        Algorithm::Pbkdf2 | Algorithm::Hkdf => {
            import_derived(c, format, data, kind, extractable, &usages, public_usages)?
        }
        _ => import_asymmetric(c, format, data, jwk, normalized)?,
    };
    let allowed = match imported.key.type_name() {
        "private" => private_usages,
        _ => public_usages,
    };
    check_usages(c, kind, &usages, allowed)?;
    if format == KeyFormat::Jwk {
        check_jwk(c, jwk, &imported.algorithm, extractable, &usages)?;
    }
    crypto_key(c, imported.key, imported.algorithm, extractable, usages)
}

/// An HMAC key: its hash, and the length the key material and `length` agree on.
fn import_hmac(
    c: &mut Context<'_>,
    format: KeyFormat,
    data: Option<Vec<u8>>,
    jwk: RootId,
    normalized: &Normalized,
    usages: &[Usage],
    public_usages: &[Usage],
) -> Result<Imported, RootedError> {
    let kind = normalized.algorithm;
    let hash = hash_member(c, normalized, "HmacImportParams")?;
    check_usages(c, kind, usages, public_usages)?;
    let bytes = secret_input(c, format, data, jwk, kind)?;
    if bytes.is_empty() {
        return Err(data_error(c, "Zero-length key is not supported"));
    }
    let data_bits = bytes.len() as u32 * BITS_PER_BYTE;
    let length = hmac_import_length(c, normalized, data_bits)?;
    let mut algorithm = KeyAlgorithm::new(kind);
    algorithm.hash = Some(hash);
    algorithm.length = Some(length);
    algorithm.hash_first = true;
    Ok(Imported {
        key: Arc::new(Key::Secret(Material::new(bytes))),
        algorithm,
    })
}

/// The bit length of an imported HMAC key: the `length` member, which must match the key
/// material, or the material's own length when there is none.
fn hmac_import_length(
    c: &mut Context<'_>,
    normalized: &Normalized,
    data_bits: u32,
) -> Result<u32, RootedError> {
    match optional_number_member(c, normalized, "length")? {
        Some(0.0) => Err(data_error(c, "Zero-length key is not supported")),
        Some(length) if !(length as u32).is_multiple_of(BITS_PER_BYTE) => Err(errors::dom(
            c,
            "Unsupported algorithm.length",
            "NotSupportedError",
        )),
        Some(length) if length as u32 != data_bits => Err(data_error(c, "Invalid key length")),
        _ => Ok(data_bits),
    }
}

/// An AES key: its material must be one of the AES key sizes.
fn import_aes(
    c: &mut Context<'_>,
    format: KeyFormat,
    data: Option<Vec<u8>>,
    jwk: RootId,
    kind: Algorithm,
    usages: &[Usage],
    public_usages: &[Usage],
) -> Result<Imported, RootedError> {
    check_usages(c, kind, usages, public_usages)?;
    let bytes = secret_input(c, format, data, jwk, kind)?;
    ensure(
        AES_KEY_BITS.contains(&(bytes.len() as u32 * BITS_PER_BYTE)),
        || data_error(c, "Invalid key length"),
    )?;
    let mut algorithm = KeyAlgorithm::new(kind);
    algorithm.length = Some(bytes.len() as u32 * BITS_PER_BYTE);
    Ok(Imported {
        key: Arc::new(Key::Secret(Material::new(bytes))),
        algorithm,
    })
}

/// PBKDF2 and HKDF keys: raw material only, and never extractable.
fn import_derived(
    c: &mut Context<'_>,
    format: KeyFormat,
    data: Option<Vec<u8>>,
    kind: Algorithm,
    extractable: bool,
    usages: &[Usage],
    public_usages: &[Usage],
) -> Result<Imported, RootedError> {
    if format != KeyFormat::Raw {
        return Err(errors::dom(
            c,
            &unimportable(kind, format),
            "NotSupportedError",
        ));
    }
    check_usages(c, kind, usages, public_usages)?;
    if extractable {
        return Err(errors::dom(
            c,
            &format!("{} keys are not extractable", kind.name()),
            "SyntaxError",
        ));
    }
    let bytes = data.unwrap_or_default();
    Ok(Imported {
        key: Arc::new(Key::Secret(Material::new(bytes))),
        algorithm: KeyAlgorithm::new(kind),
    })
}

fn invalid_key_data(c: &mut Context<'_>) -> RootedError {
    data_error(c, "Invalid keyData")
}

pub(super) fn unimportable(kind: Algorithm, format: KeyFormat) -> String {
    format!(
        "Unable to import {} using {} format",
        kind.name(),
        format_name(format)
    )
}

/// A secret key's bytes from `raw` data or an `oct` JWK.
fn secret_input(
    c: &mut Context<'_>,
    format: KeyFormat,
    data: Option<Vec<u8>>,
    jwk: RootId,
    kind: Algorithm,
) -> Result<Vec<u8>, RootedError> {
    match format {
        KeyFormat::Raw => Ok(data.unwrap_or_default()),
        KeyFormat::Jwk => {
            let kty = get(c, jwk, "kty")?;
            if c.string_text(kty)?.as_deref() != Some("oct") {
                return Err(data_error(c, "Invalid JWK \"kty\" Parameter"));
            }
            let k = get(c, jwk, "k")?;
            match c.string_text(k)? {
                Some(text) => Ok(crate::modules::buffer_codec::base64_decode(text.as_bytes())),
                None => Err(data_error(c, "Invalid JWK secret key format")),
            }
        }
        KeyFormat::Pkcs8 | KeyFormat::Spki => Err(errors::dom(
            c,
            &unimportable(kind, format),
            "NotSupportedError",
        )),
    }
}

/// An asymmetric key: its material, checked for key type, named curve and RSA parameters.
fn import_asymmetric(
    c: &mut Context<'_>,
    format: KeyFormat,
    data: Option<Vec<u8>>,
    jwk: RootId,
    normalized: &Normalized,
) -> Result<Imported, RootedError> {
    let kind = normalized.algorithm;
    let mut algorithm = KeyAlgorithm::new(kind);
    let curve = if kind.is_ec() {
        Some(curve_member(c, normalized, "EcKeyImportParams")?)
    } else {
        None
    };
    if kind.is_rsa() {
        algorithm.hash = Some(hash_member(c, normalized, "RsaHashedImportParams")?);
    }
    let owned = import_owned_key(c, format, data, jwk, kind, curve)?;
    let actual = owned.key_type().unwrap_or_default();
    if actual != kind.key_type() && !(kind == Algorithm::RsaPss && actual == "rsa-pss") {
        return Err(data_error(c, "Invalid key type"));
    }
    if let Some(curve) = curve {
        check_named_curve(c, &owned, curve)?;
        algorithm.curve = Some(curve);
    }
    if kind.is_rsa() {
        let details = owned.details().map_err(|error| keys::key_error(c, error))?;
        algorithm.modulus_length = details.modulus_length;
        algorithm.public_exponent = details.public_exponent;
    }
    Ok(Imported {
        key: Arc::new(Key::Asymmetric(owned)),
        algorithm,
    })
}

/// An imported EC key must name the `curve` its parameters asked for.
fn check_named_curve(
    c: &mut Context<'_>,
    owned: &OwnedKey,
    curve: &str,
) -> Result<(), RootedError> {
    let details = owned.details().map_err(|error| keys::key_error(c, error))?;
    let named = details.named_curve.as_deref().and_then(web_curve);
    if named != Some(curve) {
        return Err(data_error(c, "Named curve mismatch"));
    }
    Ok(())
}

/// The OpenSSL key of an asymmetric import, from the format's material.
fn import_owned_key(
    c: &mut Context<'_>,
    format: KeyFormat,
    data: Option<Vec<u8>>,
    jwk: RootId,
    kind: Algorithm,
    curve: Option<&'static str>,
) -> Result<OwnedKey, RootedError> {
    match format {
        KeyFormat::Spki | KeyFormat::Pkcs8 => {
            let (kind_of, encoding) = if format == KeyFormat::Spki {
                (KeyKind::Public, Encoding::Spki)
            } else {
                (KeyKind::Private, Encoding::Pkcs8)
            };
            let bytes = data.unwrap_or_default();
            OwnedKey::import(kind_of, &bytes, Format::Der, Some(encoding), None, None)
                .map_err(|_| invalid_key_data(c))
        }
        KeyFormat::Raw => import_raw_public(c, kind, curve, &data.unwrap_or_default()),
        KeyFormat::Jwk => import_jwk_key(c, jwk),
    }
}

/// A raw public key: an EC point, or an OKP key's bytes.
fn import_raw_public(
    c: &mut Context<'_>,
    kind: Algorithm,
    curve: Option<&'static str>,
    bytes: &[u8],
) -> Result<OwnedKey, RootedError> {
    if kind.is_ec() {
        return ec_public_from_raw(curve.unwrap_or_default(), bytes)
            .ok_or_else(|| invalid_key_data(c));
    }
    if kind.is_okp() {
        let (id, _) = kind.okp_key();
        let key = openssl::pkey::PKey::public_key_from_raw_bytes(bytes, id)
            .map_err(|_| invalid_key_data(c))?;
        return Ok(OwnedKey::Public(key));
    }
    Err(errors::dom(
        c,
        &unimportable(kind, KeyFormat::Raw),
        "NotSupportedError",
    ))
}

/// An asymmetric key from a JWK: private when it carries `d`, public otherwise.
fn import_jwk_key(c: &mut Context<'_>, jwk: RootId) -> Result<OwnedKey, RootedError> {
    let d = get(c, jwk, "d")?;
    let key_kind = if is_undefined(c, d) {
        KeyKind::Public
    } else {
        KeyKind::Private
    };
    match keys::import_jwk(c, jwk, key_kind) {
        Ok(Key::Asymmetric(owned)) => Ok(owned),
        _ => Err(invalid_key_data(c)),
    }
}

fn ec_public_from_raw(curve: &str, bytes: &[u8]) -> Option<OwnedKey> {
    use openssl::ec::{EcGroup, EcKey, EcPoint};
    let nid = openssl::nid::Nid::from_raw(unsafe {
        openssl_sys::OBJ_sn2nid(std::ffi::CString::new(openssl_curve(curve)).ok()?.as_ptr())
    });
    let group = EcGroup::from_curve_name(nid).ok()?;
    let mut context = openssl::bn::BigNumContext::new().ok()?;
    let point = EcPoint::from_bytes(&group, bytes, &mut context).ok()?;
    let key = EcKey::from_public_key(&group, &point).ok()?;
    Some(OwnedKey::Public(
        openssl::pkey::PKey::from_ec_key(key).ok()?,
    ))
}

/// `keyObject.toCryptoKey(algorithm, extractable, keyUsages)`.
pub(crate) fn key_object_to_crypto_key(
    c: &mut Context<'_>,
    object: RootId,
    algorithm: RootId,
    extractable: RootId,
    usages: RootId,
) -> Outcome {
    let call = Call {
        method: "toCryptoKey",
    };
    let Some(key) = keys::key_object_key(c, object)? else {
        return Err(errors::throw(c, CryptoError::InvalidThis("KeyObject")));
    };
    let extractable = c.truthy_rooted(extractable)?;
    let usages = call.usages(c, &[usages], Arg::First)?;
    let normalized = normalize(c, algorithm, Operation::ImportKey)?;
    if usages.is_empty() && key.type_name() != "public" {
        let message = format!(
            "Usages cannot be empty when importing a {} key.",
            key.type_name()
        );
        return Err(errors::dom(c, &message, "SyntaxError"));
    }
    import_key_object_material(c, &key, &normalized, extractable, usages)
}

/// The key material of a KeyObject, imported as the algorithm it is given for.
fn import_key_object_material(
    c: &mut Context<'_>,
    key: &Key,
    normalized: &Normalized,
    extractable: bool,
    usages: Vec<Usage>,
) -> Outcome {
    let undefined = c.undefined();
    match key {
        Key::Secret(bytes) => import_key(
            c,
            KeyFormat::Raw,
            Some(bytes.to_vec()),
            undefined,
            normalized,
            extractable,
            usages,
        ),
        Key::Asymmetric(owned) => {
            let (format, encoding) = if owned.kind() == KeyKind::Public {
                (KeyFormat::Spki, Encoding::Spki)
            } else {
                (KeyFormat::Pkcs8, Encoding::Pkcs8)
            };
            let der = owned
                .export(Format::Der, encoding, None, None)
                .map_err(|error| keys::key_error(c, error))?;
            import_key(
                c,
                format,
                Some(der),
                undefined,
                normalized,
                extractable,
                usages,
            )
        }
    }
}
