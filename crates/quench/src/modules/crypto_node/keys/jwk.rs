//! JSON Web Key import and export of asymmetric keys.

use super::Key;
use super::input::key_error;
use crate::modules::crypto_asymmetric::{Jwk, KeyError, KeyKind, OwnedKey};
use crate::modules::crypto_node::errors::CryptoError;
use crate::modules::crypto_node::{errors, object_argument, string_argument};
use crate::modules::js::{Context, Outcome, get, put};
use quench_runtime::{RootId, RootedError};
use std::collections::BTreeMap;

/// `validateOneOf(value, name, accepted)` for string choices.
fn one_of(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
    accepted: &[&str],
) -> Result<String, RootedError> {
    match c.string_text(value)? {
        Some(text) if accepted.contains(&text.as_str()) => Ok(text),
        _ => {
            let list = accepted
                .iter()
                .map(|choice| format!("'{choice}'"))
                .collect::<Vec<_>>()
                .join(", ");
            Err(errors::invalid_value(
                c,
                value,
                name,
                &format!("must be one of: {list}"),
            ))
        }
    }
}

fn base64url_field(
    c: &mut Context<'_>,
    jwk: RootId,
    name: &str,
) -> Result<Option<Vec<u8>>, RootedError> {
    let value = get(c, jwk, name)?;
    Ok(c.string_text(value)?
        .map(|text| crate::modules::buffer_codec::base64_decode(text.as_bytes())))
}

/// The JWK members `kty` names, in Node's import order.
const RSA_FIELDS: [&str; 8] = ["n", "e", "d", "p", "q", "dp", "dq", "qi"];
/// The members of an RSA public JWK: the first of `RSA_FIELDS`.
const RSA_PUBLIC_FIELDS: usize = 2;
const EC_CURVES: [&str; 4] = ["P-256", "secp256k1", "P-384", "P-521"];

/// The raw key sizes of the OKP curves (RFC 8032, RFC 7748).
const OKP_KEY_BYTES: [(&str, usize); 4] =
    [("Ed25519", 32), ("Ed448", 57), ("X25519", 32), ("X448", 56)];

fn okp_key_size(curve: &str) -> usize {
    OKP_KEY_BYTES
        .iter()
        .find(|(name, _)| *name == curve)
        .map_or(0, |(_, size)| *size)
}

/// `getKeyObjectHandleFromJwk`.
pub(crate) fn import_jwk(
    c: &mut Context<'_>,
    jwk: RootId,
    kind: KeyKind,
) -> Result<Key, RootedError> {
    object_argument(c, jwk, "key")?;
    let kty_value = get(c, jwk, "kty")?;
    let kty = one_of(c, kty_value, "key.kty", &["RSA", "EC", "OKP"])?;
    let mut fields = BTreeMap::new();
    let crv = jwk_members(c, jwk, &kty, kind == KeyKind::Private, &mut fields)?;
    owned_jwk(
        c,
        kind,
        &Jwk {
            kty,
            crv,
            alg: None,
            fields,
            oth: Vec::new(),
        },
    )
}

/// The members of a JWK of type `kty`, as Node imports them: the key's own members, and `d`
/// only for a private key. Returns the curve, for the types that name one.
fn jwk_members(
    c: &mut Context<'_>,
    jwk: RootId,
    kty: &str,
    private: bool,
    fields: &mut BTreeMap<String, Vec<u8>>,
) -> Result<Option<String>, RootedError> {
    let crv = match kty {
        "OKP" => okp_members(c, jwk, private, fields)?,
        "EC" => ec_members(c, jwk, fields)?,
        _ => rsa_members(c, jwk, private, fields)?,
    };
    if private {
        string_member(c, jwk, "d", "key.d")?;
    } else {
        for name in ["d", "p", "q", "dp", "dq", "qi"] {
            fields.remove(name);
        }
    }
    Ok(crv)
}

/// The OKP members: `crv`, `x`, and `d` for a private key, each raw key sized for its curve.
fn okp_members(
    c: &mut Context<'_>,
    jwk: RootId,
    private: bool,
    fields: &mut BTreeMap<String, Vec<u8>>,
) -> Result<Option<String>, RootedError> {
    let curve = curve_member(c, jwk, &OKP_KEY_BYTES.map(|(name, _)| name))?;
    string_member(c, jwk, "x", "key.x")?;
    if private {
        string_member(c, jwk, "d", "key.d")?;
    }
    check_okp_length(c, jwk, private, &curve)?;
    copy_fields(c, jwk, &["x", "d"], fields)?;
    if !private {
        fields.remove("d");
    }
    Ok(Some(curve))
}

/// Checks the raw key bytes (`d` for a private key, else `x`) against the OKP curve's size.
fn check_okp_length(
    c: &mut Context<'_>,
    jwk: RootId,
    private: bool,
    curve: &str,
) -> Result<(), RootedError> {
    let member = if private { "d" } else { "x" };
    let data = base64url_field(c, jwk, member)?.unwrap_or_default();
    if data.len() != okp_key_size(curve) {
        return Err(errors::throw(c, CryptoError::InvalidJwk));
    }
    Ok(())
}

/// The EC members: `crv`, `x`, `y`, and `d` for a private key.
fn ec_members(
    c: &mut Context<'_>,
    jwk: RootId,
    fields: &mut BTreeMap<String, Vec<u8>>,
) -> Result<Option<String>, RootedError> {
    let curve = curve_member(c, jwk, &EC_CURVES)?;
    for name in ["x", "y"] {
        string_member(c, jwk, name, &format!("key.{name}"))?;
    }
    copy_fields(c, jwk, &["x", "y", "d"], fields)?;
    Ok(Some(curve))
}

/// The RSA members: every key member the key's kind takes, each a string.
fn rsa_members(
    c: &mut Context<'_>,
    jwk: RootId,
    private: bool,
    fields: &mut BTreeMap<String, Vec<u8>>,
) -> Result<Option<String>, RootedError> {
    let required = if private {
        &RSA_FIELDS[..]
    } else {
        &RSA_FIELDS[..RSA_PUBLIC_FIELDS]
    };
    for &name in required {
        string_member(c, jwk, name, &format!("key.{name}"))?;
    }
    copy_fields(c, jwk, &RSA_FIELDS, fields)?;
    Ok(None)
}

/// The `crv` member, a string naming one of `curves`.
fn curve_member(c: &mut Context<'_>, jwk: RootId, curves: &[&str]) -> Result<String, RootedError> {
    let value = string_member(c, jwk, "crv", "key.crv")?;
    one_of(c, value, "key.crv", curves)
}

/// A string member of `object`, read (so its getter runs) and checked as `label` names it.
fn string_member(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
    label: &str,
) -> Result<RootId, RootedError> {
    let value = get(c, object, name)?;
    string_argument(c, value, label)?;
    Ok(value)
}

/// Copies each of `names` that the JWK holds, decoded from base64url, into `fields`.
fn copy_fields(
    c: &mut Context<'_>,
    jwk: RootId,
    names: &[&str],
    fields: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), RootedError> {
    for &name in names {
        if let Some(bytes) = base64url_field(c, jwk, name)? {
            fields.insert(name.to_owned(), bytes);
        }
    }
    Ok(())
}

/// Imports `jwk` as a key of `kind`; OpenSSL's rejections are Node's invalid JWK error.
fn owned_jwk(c: &mut Context<'_>, kind: KeyKind, jwk: &Jwk) -> Result<Key, RootedError> {
    match OwnedKey::import_jwk(kind, jwk) {
        Ok(key) => Ok(Key::Asymmetric(key)),
        Err(KeyError::OpenSsl(_) | KeyError::InvalidJwk | KeyError::Unsupported(_)) => {
            Err(errors::throw(c, CryptoError::InvalidJwk))
        }
        Err(error) => Err(key_error(c, error)),
    }
}

/// The JWK members of a Jwk, in the order Node writes them.
fn jwk_member_order(kty: &str, private: bool) -> &'static [&'static str] {
    match (kty, private) {
        ("RSA", false) => &["kty", "n", "e"],
        ("RSA", true) => &["kty", "n", "e", "d", "p", "q", "dp", "dq", "qi"],
        ("EC", false) => &["kty", "x", "y", "crv"],
        ("EC", true) => &["kty", "x", "y", "crv", "d"],
        (_, false) => &["crv", "x", "kty"],
        (_, true) => &["crv", "d", "x", "kty"],
    }
}

/// `exportJwk`: the key as a JWK object.
pub(crate) fn export_jwk(c: &mut Context<'_>, key: &Key) -> Outcome {
    let result = c.object_rooted()?;
    match key {
        Key::Secret(bytes) => {
            let kty = c.string_rooted("oct");
            put(c, result, "kty", kty)?;
            let k = c.string_rooted(&crate::modules::buffer_codec::base64_encode(
                bytes, false, true,
            ));
            put(c, result, "k", k)?;
        }
        Key::Asymmetric(owned) => {
            let jwk = owned
                .export_jwk_with_flags(false)
                .map_err(|error| key_error(c, error))?;
            for &member in jwk_member_order(&jwk.kty, owned.kind() == KeyKind::Private) {
                let value = match member {
                    "kty" => c.string_rooted(&jwk.kty),
                    "crv" => c.string_rooted(jwk.crv.as_deref().unwrap_or_default()),
                    field => match jwk.fields.get(field) {
                        Some(bytes) => c.string_rooted(
                            &crate::modules::buffer_codec::base64_encode(bytes, false, true),
                        ),
                        None => continue,
                    },
                };
                put(c, result, member, value)?;
            }
        }
    }
    Ok(result)
}
