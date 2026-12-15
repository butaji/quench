//! JSON Web Key import and export: the members of RSA, EC, OKP and AKP keys.
//! JWK strings are transient projections; decoded private components are owned by `Jwk`
//! and scrubbed as soon as they are no longer needed.
use super::super::crypto_asymmetric::Jwk;
use super::*;
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

/// The largest count of RSA "oth" primes a JWK may carry.
const MAX_OTHER_PRIMES: f64 = 8.0;

/// Imports a JWK object as a key of `kind`.
pub(super) fn import_jwk(
    c: &mut Context<'_>,
    object: RootId,
    kind: KeyKind,
) -> Result<Arc<OwnedKey>, RootedError> {
    let mut jwk = jwk_header(c, object)?;
    for name in jwk_member_names(&jwk.kty) {
        read_jwk_member(c, object, name, &mut jwk)?;
    }
    if jwk.kty == "RSA" {
        read_other_primes(c, object, &mut jwk)?;
    }
    if kind == KeyKind::Private && !has_private_material(&jwk) {
        return Err(throw_plain_coded(
            c,
            ErrorClass::TypeError,
            codes::CRYPTO_INVALID_JWK,
            "JWK does not contain private key material",
        ));
    }
    let owned =
        OwnedKey::import_jwk(kind, &jwk).map_err(|error| jwk_import_error(c, &jwk.kty, error))?;
    Ok(Arc::new(owned))
}

/// The key type a JWK names, then the curve (or, for AKP, the algorithm) it carries.
fn jwk_header(c: &mut Context<'_>, object: RootId) -> Result<Jwk, RootedError> {
    let kty = get(c, object, "kty")?;
    let kty = c.string_text(kty)?.ok_or_else(|| {
        throw_plain_coded(
            c,
            ErrorClass::TypeError,
            codes::CRYPTO_INVALID_JWK,
            "Invalid JWK key",
        )
    })?;
    let mut jwk = Jwk {
        kty,
        crv: None,
        alg: None,
        fields: Default::default(),
        oth: Vec::new(),
    };
    if !matches!(jwk.kty.as_str(), "RSA" | "EC" | "OKP" | "AKP") {
        return Err(throw_plain_coded(
            c,
            ErrorClass::TypeError,
            codes::CRYPTO_INVALID_JWK,
            &format!("{} is not a supported JWK key type", jwk.kty),
        ));
    }
    if jwk.kty == "AKP" {
        let alg = get(c, object, "alg")?;
        jwk.alg = c.string_text(alg)?;
        if jwk.alg.is_none() {
            return Err(native_error(c, KeyError::UnsupportedJwkAlgorithm));
        }
    } else if jwk.kty != "RSA" {
        let crv = get(c, object, "crv")?;
        jwk.crv = c.string_text(crv)?;
    }
    Ok(jwk)
}

/// The members a key type reads, in the order the import reads them.
fn jwk_member_names(kty: &str) -> &'static [&'static str] {
    match kty {
        "RSA" => &["n", "e", "d", "p", "q", "dp", "dq", "qi"],
        "EC" => &["x", "y", "d"],
        "AKP" => &["pub", "priv"],
        _ => &["x", "d"],
    }
}

/// Reads one member, decoding its base64url text into `jwk`. The CRT primes are read only
/// alongside `d`; a present private member that is not a string is malformed.
fn read_jwk_member(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
    jwk: &mut Jwk,
) -> Result<(), RootedError> {
    if matches!(name, "p" | "q" | "dp" | "dq" | "qi") && !jwk.fields.contains_key("d") {
        return Ok(());
    }
    let value = get(c, object, name)?;
    if let Some(mut text) = c.string_text(value)? {
        let bytes = crate::modules::buffer_codec::base64_decode(text.as_bytes());
        crate::modules::crypto_secret_material::cleanse(unsafe { text.as_bytes_mut() });
        jwk.fields.insert(name.into(), bytes);
        return Ok(());
    }
    if matches!(name, "d" | "pub" | "priv")
        && !c.rooted_value(value).is_some_and(|v| v.is_undefined())
    {
        // A missing private component has its own Node error, but a
        // present component of the wrong type is malformed JWK data.
        return Err(throw_plain_coded(
            c,
            ErrorClass::TypeError,
            codes::CRYPTO_INVALID_JWK,
            &format!("Invalid JWK {} key", jwk.kty),
        ));
    }
    Ok(())
}

fn has_private_material(jwk: &Jwk) -> bool {
    if jwk.kty == "AKP" {
        jwk.fields.contains_key("priv")
    } else {
        jwk.fields.contains_key("d")
    }
}

/// An RSA JWK's additional primes (`oth`), each with its `r`, `d` and `t` components.
fn read_other_primes(
    c: &mut Context<'_>,
    object: RootId,
    jwk: &mut Jwk,
) -> Result<(), RootedError> {
    let other_primes = get(c, object, "oth")?;
    if c.rooted_value(other_primes)
        .is_some_and(|value| value.is_undefined())
    {
        return Ok(());
    }
    if !c.is_array_rooted(other_primes)? {
        return Err(invalid_rsa_jwk(c));
    }
    let length_value = get(c, other_primes, "length")?;
    let length = c.to_number(length_value)?;
    if !length.is_finite() || length < 0.0 || length > MAX_OTHER_PRIMES {
        return Err(invalid_rsa_jwk(c));
    }
    for index in 0..length as usize {
        let index = c.number(index as f64);
        let item = c.get_property_rooted(other_primes, index)?;
        if !c.is_object_rooted(item)? || c.is_array_rooted(item)? {
            return Err(invalid_rsa_jwk(c));
        }
        jwk.oth.push(read_prime_components(c, item)?);
    }
    Ok(())
}

/// One additional prime's `r`, `d` and `t` components, decoded.
fn read_prime_components(c: &mut Context<'_>, item: RootId) -> Result<[Vec<u8>; 3], RootedError> {
    let mut components = [Vec::new(), Vec::new(), Vec::new()];
    for (slot, name) in components.iter_mut().zip(["r", "d", "t"]) {
        let value = get(c, item, name)?;
        let Some(mut text) = c.string_text(value)? else {
            return Err(invalid_rsa_jwk(c));
        };
        *slot = crate::modules::buffer_codec::base64_decode(text.as_bytes());
        crate::modules::crypto_secret_material::cleanse(unsafe { text.as_bytes_mut() });
    }
    Ok(components)
}

fn invalid_rsa_jwk(c: &mut Context<'_>) -> RootedError {
    throw_plain_coded(
        c,
        ErrorClass::TypeError,
        codes::CRYPTO_INVALID_JWK,
        "Invalid JWK RSA key",
    )
}

/// The error a rejected JWK reports: its key type's invalid-JWK message for an invalid key,
/// or the native error otherwise.
fn jwk_import_error(c: &mut Context<'_>, kty: &str, error: KeyError) -> RootedError {
    let text = match kty {
        "RSA" => "Invalid JWK RSA key",
        "EC" => "Invalid JWK EC key",
        "OKP" => "Invalid JWK OKP key",
        "AKP" => "Invalid JWK AKP key",
        _ => "Invalid JWK key",
    };
    match error {
        KeyError::InvalidJwk => {
            throw_plain_coded(c, ErrorClass::TypeError, codes::CRYPTO_INVALID_JWK, text)
        }
        error => native_error(c, error),
    }
}

/// The JWK of `handle`'s key, defined on `target`.
pub(crate) fn export_jwk(
    c: &mut Context<'_>,
    handle: RootId,
    target: RootId,
    allow_rsa_pss: bool,
) -> Result<RootId, RootedError> {
    let key = live_key(c, handle)?;
    export_owned_jwk(c, &key, target, allow_rsa_pss)
}

/// Defines `key`'s JWK members on `target`, in the order Node's native export inserts them:
/// that order is observable through ownKeys and JSON.
pub(crate) fn export_owned_jwk(
    c: &mut Context<'_>,
    key: &OwnedKey,
    target: RootId,
    allow_rsa_pss: bool,
) -> Result<RootId, RootedError> {
    let jwk = key
        .export_jwk_with_flags(allow_rsa_pss)
        .map_err(|e| native_error(c, e))?;
    let value = c.string_rooted(&jwk.kty);
    install_members(
        c,
        target,
        &[Member::Data(Key::Name("kty"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[value],
    )?;
    if let Some(alg) = &jwk.alg {
        let value = c.string_rooted(alg);
        install_members(
            c,
            target,
            &[Member::Data(Key::Name("alg"), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    for name in jwk_export_member_names(&jwk.kty) {
        if *name == "crv" {
            if let Some(crv) = &jwk.crv {
                let value = c.string_rooted(crv);
                {
                    let member_key = c.string_rooted(name);
                    install_members(
                        c,
                        target,
                        &[Member::Data(Key::Rooted(member_key), DataValue::Capture(0))],
                        Attrs::ENUMERABLE,
                        &[value],
                    )?;
                }
            }
        } else if let Some(bytes) = jwk.fields.get(*name) {
            define_base64_member(c, target, name, bytes)?;
        }
    }
    if !jwk.oth.is_empty() {
        define_other_primes(c, target, &jwk.oth)?;
    }
    Ok(target)
}

/// The members a key type exports, in the order Node defines them.
fn jwk_export_member_names(kty: &str) -> &'static [&'static str] {
    match kty {
        "RSA" => &["n", "e", "d", "p", "q", "dp", "dq", "qi"],
        "EC" => &["x", "y", "crv", "d"],
        "OKP" => &["crv", "x", "d"],
        "AKP" => &["pub", "priv"],
        _ => &[],
    }
}

/// Defines `bytes` as base64url text on `target` under `name`.
fn define_base64_member(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    bytes: &[u8],
) -> Result<(), RootedError> {
    let mut text = crate::modules::buffer_codec::base64_encode(bytes, false, true);
    let value = c.string_rooted(&text);
    crate::modules::crypto_secret_material::cleanse(unsafe { text.as_bytes_mut() });
    {
        let member_key = c.string_rooted(name);
        install_members(
            c,
            target,
            &[Member::Data(Key::Rooted(member_key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )
    }
}

/// The RSA `oth` array: one object per additional prime, with its `r`, `d` and `t` members.
fn define_other_primes(
    c: &mut Context<'_>,
    target: RootId,
    oth: &[[Vec<u8>; 3]],
) -> Result<(), RootedError> {
    let mut values = Vec::with_capacity(oth.len());
    for [r, d, t] in oth {
        let item = c.object_rooted()?;
        for (name, bytes) in [("r", r), ("d", d), ("t", t)] {
            define_base64_member(c, item, name, bytes)?;
        }
        values.push(item);
    }
    let value = c.array_rooted(&values)?;
    install_members(
        c,
        target,
        &[Member::Data(Key::Name("oth"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[value],
    )
}
