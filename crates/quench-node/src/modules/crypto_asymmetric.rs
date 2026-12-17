//! Owned asymmetric key material; VM slots retain this owner, never DER bytes.
use foreign_types::{ForeignType, ForeignTypeRef};
use openssl::{
    bn::{BigNum, BigNumContext},
    ec::PointConversionForm,
    error::ErrorStack,
    nid::Nid,
    pkey::{Id, PKey, PKeyRef, Private, Public},
};
use std::collections::BTreeMap;

mod export;
mod ffi;
mod import;
mod jwk_export;
mod jwk_import;
mod pqc;
mod private_read;
mod raw;

use crate::modules::crypto_secret_job_shared_vm::BITS_PER_BYTE;
use ffi::{EVP_PKEY_eq, EVP_PKEY_private_check};
use pqc::octet_param;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    Public,
    Private,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Der,
    Pem,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Pkcs1,
    Pkcs8,
    Spki,
    Sec1,
}
#[derive(Debug)]
pub enum KeyError {
    OpenSsl(ErrorStack),
    Unsupported(&'static str),
    InvalidRawKey,
    UnsupportedPrivatePkcs1,
    InvalidCurve(String),
    UnsupportedJwkCurve(String),
    UnsupportedJwkAlgorithm,
    UnsupportedJwkKeyType,
    MissingKeySeed,
    InvalidJwk,
    MissingPassphrase,
}
impl From<ErrorStack> for KeyError {
    fn from(e: ErrorStack) -> Self {
        Self::OpenSsl(e)
    }
}
#[derive(Clone)]
pub enum OwnedKey {
    Public(PKey<Public>),
    Private(PKey<Private>),
}
#[derive(Debug, Default)]
pub struct Details {
    pub modulus_length: Option<u32>,
    pub public_exponent: Option<Vec<u8>>,
    pub divisor_length: Option<u32>,
    pub named_curve: Option<String>,
    pub hash_algorithm: Option<String>,
    pub mgf1_hash_algorithm: Option<String>,
    pub salt_length: Option<i32>,
}
#[derive(Clone, Debug)]
pub struct Jwk {
    pub kty: String,
    pub crv: Option<String>,
    pub alg: Option<String>,
    pub fields: BTreeMap<String, Vec<u8>>,
    pub oth: Vec<[Vec<u8>; 3]>,
}
impl Drop for Jwk {
    fn drop(&mut self) {
        for bytes in self.fields.values_mut() {
            super::crypto_secret_material::cleanse(bytes)
        }
        for [r, d, t] in &mut self.oth {
            super::crypto_secret_material::cleanse(r);
            super::crypto_secret_material::cleanse(d);
            super::crypto_secret_material::cleanse(t);
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawFormat {
    Public,
    Private,
    Seed,
}
/// The key-type name of each OpenSSL key identifier; both DH identifiers are "dh".
const KEY_TYPES: &[(Id, &str)] = &[
    (Id::RSA, "rsa"),
    (Id::RSA_PSS, "rsa-pss"),
    (Id::EC, "ec"),
    (Id::DSA, "dsa"),
    (Id::DH, "dh"),
    (Id::DHX, "dh"),
    (Id::ED25519, "ed25519"),
    (Id::ED448, "ed448"),
    (Id::X25519, "x25519"),
    (Id::X448, "x448"),
];

fn curve(name: &str) -> Option<Nid> {
    match name {
        "P-256" => Some(Nid::X9_62_PRIME256V1),
        "P-384" => Some(Nid::SECP384R1),
        "P-521" => Some(Nid::SECP521R1),
        "secp256k1" => Some(Nid::SECP256K1),
        _ => None,
    }
}
fn secure_bn(bytes: &[u8]) -> Result<BigNum, ErrorStack> {
    let mut n = BigNum::new_secure()?;
    n.copy_from_slice(bytes)?;
    Ok(n)
}
impl OwnedKey {
    /// Mirrors CheckEcKeyData with actual public/private provider checks.
    pub fn check_ec_key_data(&self) -> bool {
        let _errors = super::crypto_provider_facts::ErrorScope::new();
        if self.key_type() != Some("ec") {
            return false;
        }
        let ctx = unsafe { openssl_sys::EVP_PKEY_CTX_new(self.raw(), std::ptr::null_mut()) };
        if ctx.is_null() {
            return false;
        }
        let ok = unsafe {
            if self.kind() == KeyKind::Private {
                EVP_PKEY_private_check(ctx)
            } else {
                openssl_sys::EVP_PKEY_public_check(ctx)
            }
        };
        unsafe { openssl_sys::EVP_PKEY_CTX_free(ctx) };
        ok == 1
    }
    pub fn kind(&self) -> KeyKind {
        match self {
            Self::Public(_) => KeyKind::Public,
            Self::Private(_) => KeyKind::Private,
        }
    }
    pub fn raw(&self) -> *mut openssl_sys::EVP_PKEY {
        match self {
            Self::Public(k) => k.as_ptr(),
            Self::Private(k) => k.as_ptr(),
        }
    }
    /// Borrow a public-only API view of the same live native owner. The public
    /// marker permits fewer operations; it does not assert private ownership.
    pub fn public_ref(&self) -> &PKeyRef<Public> {
        unsafe { PKeyRef::from_ptr(self.raw()) }
    }
    pub fn private_ref(&self) -> Option<&PKeyRef<Private>> {
        match self {
            Self::Private(k) => Some(k),
            Self::Public(..) => None,
        }
    }
    pub fn to_public(&self) -> Result<Self, KeyError> {
        Ok(Self::Public(PKey::public_key_from_der(
            &self.public_ref().public_key_to_der()?,
        )?))
    }
    pub fn equals(&self, other: &Self) -> bool {
        self.kind() == other.kind() && unsafe { EVP_PKEY_eq(self.raw(), other.raw()) } == 1
    }
    pub fn key_type(&self) -> Option<&'static str> {
        let id = self.public_ref().id();
        KEY_TYPES
            .iter()
            .find(|(known, _)| *known == id)
            .map(|&(_, name)| name)
    }
    /// Native provider algorithm identity, including algorithms without legacy IDs.
    pub fn key_type_name(&self) -> Option<String> {
        super::crypto_provider_facts::key_algorithm_for(self.raw())
            .and_then(|algorithm| algorithm.public_name())
    }
    pub fn raw_public(&self, compressed: bool) -> Result<Vec<u8>, KeyError> {
        if self.is_pqc() {
            return octet_param(self.raw(), c"pub");
        }
        if self.key_type() == Some("ec") {
            let key = self.public_ref().ec_key()?;
            let mut ctx = BigNumContext::new()?;
            Ok(key.public_key().to_bytes(
                key.group(),
                if compressed {
                    PointConversionForm::COMPRESSED
                } else {
                    PointConversionForm::UNCOMPRESSED
                },
                &mut ctx,
            )?)
        } else {
            Ok(self.public_ref().raw_public_key()?)
        }
    }
    pub fn raw_private(&self) -> Result<Vec<u8>, KeyError> {
        let key = self
            .private_ref()
            .ok_or(KeyError::Unsupported("private key required"))?;
        if self.is_pqc() {
            let algorithm = self.key_type_name().unwrap_or_default();
            let family = super::crypto_provider_facts::key_algorithm(&algorithm)
                .map(|algorithm| algorithm.family);
            return octet_param(
                self.raw(),
                if matches!(
                    family,
                    Some(super::crypto_provider_facts::KeyFamily::SlhDsa)
                ) {
                    c"priv"
                } else {
                    c"seed"
                },
            );
        }
        if self.key_type() == Some("ec") {
            let ec = key.ec_key()?;
            Ok(ec
                .private_key()
                .to_vec_padded(ec.group().degree().div_ceil(BITS_PER_BYTE) as i32)?)
        } else {
            Ok(key.raw_private_key()?)
        }
    }
    fn is_pqc(&self) -> bool {
        self.key_type_name()
            .and_then(|name| super::crypto_provider_facts::key_algorithm(&name))
            .is_some_and(|algorithm| algorithm.is_pqc())
    }
}
