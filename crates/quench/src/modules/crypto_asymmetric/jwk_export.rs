use super::super::crypto_provider_facts::{self, KeyFamily};
use super::ffi::{
    RSA_get_multi_prime_extra_count, RSA_get0_multi_prime_crt_params, RSA_get0_multi_prime_factors,
};
use super::pqc::octet_param;
use super::{Jwk, KeyError, KeyKind, OwnedKey};
use crate::modules::node_errors_shared_vm::ensure;
use foreign_types::{ForeignType, ForeignTypeRef};
use openssl::{
    bn::{BigNum, BigNumContext, BigNumRef},
    nid::Nid,
    pkey::Private,
    rsa::Rsa,
};
use std::{collections::BTreeMap, ffi::CStr};

type KeyPair = (&'static str, Option<String>);

fn jwk_curve(nid: Nid) -> Option<&'static str> {
    match nid {
        Nid::X9_62_PRIME256V1 => Some("P-256"),
        Nid::SECP384R1 => Some("P-384"),
        Nid::SECP521R1 => Some("P-521"),
        Nid::SECP256K1 => Some("secp256k1"),
        _ => None,
    }
}

fn octets(value: *const openssl_sys::BIGNUM) -> Result<Vec<u8>, KeyError> {
    if value.is_null() {
        return Err(KeyError::InvalidJwk);
    }
    Ok(unsafe { BigNumRef::from_ptr(value.cast_mut()) }.to_vec())
}

/// The most primes past the first two an RSA key may have.
const MAX_EXTRA_PRIMES: i32 = 8;

fn export_multi_prime(k: &Rsa<Private>, jwk: &mut Jwk) -> Result<(), KeyError> {
    let count = unsafe { RSA_get_multi_prime_extra_count(k.as_ptr()) };
    ensure(!(0..=MAX_EXTRA_PRIMES).contains(&count), || {
        KeyError::InvalidJwk
    })?;
    if count == 0 {
        return Ok(());
    }
    let count = count as usize;
    let mut primes = vec![std::ptr::null(); count];
    let mut exps = vec![std::ptr::null(); count];
    let mut coeffs = vec![std::ptr::null(); count];
    if unsafe { RSA_get0_multi_prime_factors(k.as_ptr(), primes.as_mut_ptr()) } != 1
        || unsafe {
            RSA_get0_multi_prime_crt_params(k.as_ptr(), exps.as_mut_ptr(), coeffs.as_mut_ptr())
        } != 1
    {
        return Err(KeyError::InvalidJwk);
    }
    for ((r, d), t) in primes.into_iter().zip(exps).zip(coeffs) {
        jwk.oth.push([octets(r)?, octets(d)?, octets(t)?]);
    }
    Ok(())
}

fn export_rsa_private(k: &Rsa<Private>, jwk: &mut Jwk) -> Result<(), KeyError> {
    let parts: [(&str, Option<&BigNumRef>); 6] = [
        ("d", Some(k.d())),
        ("p", k.p()),
        ("q", k.q()),
        ("dp", k.dmp1()),
        ("dq", k.dmq1()),
        ("qi", k.iqmp()),
    ];
    for (name, value) in parts {
        jwk.fields
            .insert(name.into(), value.ok_or(KeyError::InvalidJwk)?.to_vec());
    }
    export_multi_prime(k, jwk)
}

impl OwnedKey {
    fn export_rsa_jwk(&self, jwk: &mut Jwk) -> Result<KeyPair, KeyError> {
        let k = self.public_ref().rsa()?;
        jwk.fields.insert("n".into(), k.n().to_vec());
        jwk.fields.insert("e".into(), k.e().to_vec());
        if let Some(p) = self.private_ref() {
            export_rsa_private(&p.rsa()?, jwk)?;
        }
        Ok(("RSA", None))
    }
    fn export_ec_jwk(&self, jwk: &mut Jwk) -> Result<KeyPair, KeyError> {
        let k = self.public_ref().ec_key()?;
        let group = k.group();
        let curve = group
            .curve_name()
            .ok_or(KeyError::Unsupported("unnamed EC curve"))?;
        let crv = jwk_curve(curve).ok_or_else(|| {
            KeyError::UnsupportedJwkCurve(curve.short_name().unwrap_or("unknown").to_owned())
        })?;
        let width = group.degree().div_ceil(u8::BITS) as i32;
        let mut x = BigNum::new()?;
        let mut y = BigNum::new()?;
        let mut ctx = BigNumContext::new()?;
        k.public_key()
            .affine_coordinates_gfp(group, &mut x, &mut y, &mut ctx)?;
        jwk.fields.insert("x".into(), x.to_vec_padded(width)?);
        jwk.fields.insert("y".into(), y.to_vec_padded(width)?);
        if let Some(p) = self.private_ref() {
            jwk.fields
                .insert("d".into(), p.ec_key()?.private_key().to_vec_padded(width)?);
        }
        Ok(("EC", Some(crv.into())))
    }
    fn export_okp_jwk(&self, ty: &str, jwk: &mut Jwk) -> Result<KeyPair, KeyError> {
        jwk.fields
            .insert("x".into(), self.public_ref().raw_public_key()?);
        if let Some(p) = self.private_ref() {
            jwk.fields.insert("d".into(), p.raw_private_key()?);
        }
        let crv = match ty {
            "ed25519" => "Ed25519",
            "ed448" => "Ed448",
            "x25519" => "X25519",
            _ => "X448",
        };
        Ok(("OKP", Some(crv.into())))
    }
    /// Exports the AKP params; the private param is the seed, or the full
    /// private component for SLH-DSA, which has no seed.
    fn export_akp(
        &self,
        slh_dsa: bool,
        fields: &mut BTreeMap<String, Vec<u8>>,
    ) -> Result<(), KeyError> {
        fields.insert("pub".into(), octet_param(self.raw(), c"pub")?);
        if self.kind() == KeyKind::Private {
            let private_param: &CStr = if slh_dsa { c"priv" } else { c"seed" };
            fields.insert(
                "priv".into(),
                octet_param(self.raw(), private_param).map_err(|_| KeyError::MissingKeySeed)?,
            );
        }
        Ok(())
    }
    pub fn export_jwk_with_flags(&self, allow_rsa_pss: bool) -> Result<Jwk, KeyError> {
        let mut jwk = Jwk {
            kty: String::new(),
            crv: None,
            alg: None,
            fields: BTreeMap::new(),
            oth: Vec::new(),
        };
        if let Some(algorithm) = self
            .key_type_name()
            .and_then(|name| crypto_provider_facts::key_algorithm(&name))
            .filter(|algorithm| algorithm.is_pqc())
        {
            let slh_dsa = algorithm.family == KeyFamily::SlhDsa;
            self.export_akp(slh_dsa, &mut jwk.fields)?;
            jwk.kty = "AKP".into();
            jwk.alg = Some(algorithm.name().into());
            return Ok(jwk);
        }
        let (kty, crv) = match self.key_type() {
            Some("rsa" | "rsa-pss") if self.key_type() == Some("rsa") || allow_rsa_pss => {
                self.export_rsa_jwk(&mut jwk)?
            }
            Some("ec") => self.export_ec_jwk(&mut jwk)?,
            Some(ty @ ("ed25519" | "ed448" | "x25519" | "x448")) => {
                self.export_okp_jwk(ty, &mut jwk)?
            }
            _ => return Err(KeyError::UnsupportedJwkKeyType),
        };
        jwk.kty = kty.into();
        jwk.crv = crv;
        Ok(jwk)
    }
}
