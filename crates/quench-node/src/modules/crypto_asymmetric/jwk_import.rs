use super::ffi::RSA_set0_multi_prime_params;
use super::pqc::import_akp_jwk;
use super::{Jwk, KeyError, KeyKind, OwnedKey, curve, secure_bn};
use foreign_types::ForeignType;
use openssl::{
    bn::{BigNum, BigNumContext},
    ec::{EcGroup, EcKey, EcPoint},
    pkey::{Id, PKey, Private},
    rsa::Rsa,
};
use std::ffi::c_int;

fn okp(name: &str) -> Option<Id> {
    match name {
        "Ed25519" => Some(Id::ED25519),
        "Ed448" => Some(Id::ED448),
        "X25519" => Some(Id::X25519),
        "X448" => Some(Id::X448),
        _ => None,
    }
}

fn ec_jwk_coordinate(jwk: &Jwk, name: &'static str, size: usize) -> Result<Vec<u8>, KeyError> {
    let bytes = jwk.fields.get(name).ok_or(KeyError::InvalidJwk)?;
    let leading_zeroes = bytes.iter().take_while(|byte| **byte == 0).count();
    let magnitude = &bytes[leading_zeroes..];
    if magnitude.len() > size {
        return Err(KeyError::InvalidJwk);
    }
    let mut coordinate = vec![0; size];
    let offset = size - magnitude.len();
    coordinate[offset..].copy_from_slice(magnitude);
    Ok(coordinate)
}

fn jwk_field<'a>(jwk: &'a Jwk, name: &'static str) -> Result<&'a [u8], KeyError> {
    jwk.fields
        .get(name)
        .map(Vec::as_slice)
        .ok_or(KeyError::InvalidJwk)
}

fn jwk_bn(jwk: &Jwk, name: &'static str) -> Result<BigNum, KeyError> {
    secure_bn(jwk_field(jwk, name)?).map_err(KeyError::OpenSsl)
}

fn multi_prime_column(oth: &[[Vec<u8>; 3]], index: usize) -> Result<Vec<BigNum>, KeyError> {
    oth.iter()
        .map(|entry| secure_bn(&entry[index]).map_err(|_| KeyError::InvalidJwk))
        .collect()
}

fn bn_pointers(values: &[BigNum]) -> Vec<*mut openssl_sys::BIGNUM> {
    values.iter().map(|value| value.as_ptr()).collect()
}

/// Hands the additional RSA primes to OpenSSL, which takes ownership of the
/// BIGNUMs on success.
/// The position of the coefficient in a multi-prime `oth` entry: prime, exponent, then coefficient.
const OTH_COEFFICIENT: usize = 2;

fn attach_multi_prime(rsa: &Rsa<Private>, oth: &[[Vec<u8>; 3]]) -> Result<(), KeyError> {
    let mut primes = multi_prime_column(oth, 0)?;
    let mut exps = multi_prime_column(oth, 1)?;
    let mut coeffs = multi_prime_column(oth, OTH_COEFFICIENT)?;
    let mut prime_ptrs = bn_pointers(&primes);
    let mut exp_ptrs = bn_pointers(&exps);
    let mut coeff_ptrs = bn_pointers(&coeffs);
    let count = c_int::try_from(prime_ptrs.len()).map_err(|_| KeyError::InvalidJwk)?;
    if unsafe {
        RSA_set0_multi_prime_params(
            rsa.as_ptr(),
            prime_ptrs.as_mut_ptr(),
            exp_ptrs.as_mut_ptr(),
            coeff_ptrs.as_mut_ptr(),
            count,
        )
    } != 1
    {
        return Err(KeyError::InvalidJwk);
    }
    for value in primes
        .drain(..)
        .chain(exps.drain(..))
        .chain(coeffs.drain(..))
    {
        std::mem::forget(value);
    }
    Ok(())
}

fn import_rsa_jwk(jwk: &Jwk) -> Result<OwnedKey, KeyError> {
    if !jwk.fields.contains_key("d") {
        let rsa = Rsa::from_public_components(jwk_bn(jwk, "n")?, jwk_bn(jwk, "e")?)?;
        return Ok(OwnedKey::Public(PKey::from_rsa(rsa)?));
    }
    let rsa = Rsa::from_private_components(
        jwk_bn(jwk, "n")?,
        jwk_bn(jwk, "e")?,
        jwk_bn(jwk, "d")?,
        jwk_bn(jwk, "p")?,
        jwk_bn(jwk, "q")?,
        jwk_bn(jwk, "dp")?,
        jwk_bn(jwk, "dq")?,
        jwk_bn(jwk, "qi")?,
    )
    .map_err(|_| KeyError::InvalidJwk)?;
    if !jwk.oth.is_empty() {
        attach_multi_prime(&rsa, &jwk.oth)?;
    }
    rsa.check_key().map_err(|_| KeyError::InvalidJwk)?;
    Ok(OwnedKey::Private(PKey::from_rsa(rsa)?))
}

/// The SEC1 tag of an uncompressed EC point: `0x04` then x and y.
const UNCOMPRESSED_POINT: u8 = 4;

fn import_ec_jwk(jwk: &Jwk) -> Result<OwnedKey, KeyError> {
    let name = jwk.crv.as_deref().ok_or(KeyError::InvalidJwk)?;
    let nid = curve(name).ok_or_else(|| KeyError::InvalidCurve(name.to_owned()))?;
    let group = EcGroup::from_curve_name(nid)?;
    let coordinate_size = (group.degree() as usize).div_ceil(u8::BITS as usize);
    let mut point = vec![UNCOMPRESSED_POINT];
    point.extend(ec_jwk_coordinate(jwk, "x", coordinate_size)?);
    point.extend(ec_jwk_coordinate(jwk, "y", coordinate_size)?);
    let mut ctx = BigNumContext::new()?;
    let point = EcPoint::from_bytes(&group, &point, &mut ctx).map_err(|_| KeyError::InvalidJwk)?;
    if jwk.fields.contains_key("d") {
        let d = jwk_bn(jwk, "d")?;
        let key =
            EcKey::from_private_components(&group, &d, &point).map_err(|_| KeyError::InvalidJwk)?;
        key.check_key().map_err(|_| KeyError::InvalidJwk)?;
        Ok(OwnedKey::Private(PKey::from_ec_key(key)?))
    } else {
        let key = EcKey::from_public_key(&group, &point).map_err(|_| KeyError::InvalidJwk)?;
        key.check_key().map_err(|_| KeyError::InvalidJwk)?;
        Ok(OwnedKey::Public(PKey::from_ec_key(key)?))
    }
}

fn import_okp_jwk(jwk: &Jwk) -> Result<OwnedKey, KeyError> {
    let id = okp(jwk.crv.as_deref().ok_or(KeyError::InvalidJwk)?).ok_or(KeyError::InvalidJwk)?;
    if let Some(d) = jwk.fields.get("d") {
        let key = PKey::private_key_from_raw_bytes(d, id)?;
        if key.raw_public_key()?.as_slice() != jwk_field(jwk, "x")? {
            return Err(KeyError::InvalidJwk);
        }
        Ok(OwnedKey::Private(key))
    } else {
        Ok(OwnedKey::Public(PKey::public_key_from_raw_bytes(
            jwk_field(jwk, "x")?,
            id,
        )?))
    }
}

impl OwnedKey {
    pub fn import_jwk(kind: KeyKind, jwk: &Jwk) -> Result<Self, KeyError> {
        let key = match jwk.kty.as_str() {
            "AKP" => import_akp_jwk(kind, jwk)?,
            "RSA" => import_rsa_jwk(jwk)?,
            "EC" => import_ec_jwk(jwk)?,
            "OKP" => import_okp_jwk(jwk)?,
            _ => return Err(KeyError::Unsupported("JWK key type")),
        };
        match (kind, key) {
            (KeyKind::Private, Self::Public(_)) => Err(KeyError::InvalidJwk),
            (KeyKind::Public, key) => key.to_public(),
            (_, key) => Ok(key),
        }
    }
}
