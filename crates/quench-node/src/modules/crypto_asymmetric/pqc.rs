use super::super::crypto_provider_facts::{self, KeyAlgorithm, KeyFamily};
use super::{Format, Jwk, KeyError, KeyKind, OwnedKey};
use foreign_types::{ForeignType, ForeignTypeRef};
use openssl::{
    asn1::Asn1Object,
    error::ErrorStack,
    pkey::{PKey, PKeyRef, Private},
};
use std::ffi::{CStr, CString};
use crate::modules::node_errors_shared_vm::ensure;

/// DER tags used by the PKCS#8 and SubjectPublicKeyInfo encodings of PQC keys.
pub(super) const DER_INTEGER: u8 = 0x02;
pub(super) const DER_OCTET_STRING: u8 = 0x04;
pub(super) const DER_OID: u8 = 0x06;
pub(super) const DER_SEQUENCE: u8 = 0x30;
/// The flag of a DER length in long form, and the lengths below which the short form (one byte) is used.
pub(super) const DER_LONG_FORM_FLAG: u8 = 0x80;
pub(super) const DER_SHORT_FORM_LIMIT: usize = 128;
/// Header capacity a TLV reserves beyond its value (tag and length).
const DER_HEADER_RESERVE: usize = 6;
/// The primitive context-specific tag [0] that marks seed-only ML-DSA private material.
const PQC_SEED_TAG: u8 = 0x80;
/// Base64 characters on a PEM body line.
const PEM_LINE_CHARS: usize = 64;
/// Private key bytes of ML-DSA and ML-KEM keys in JWK form.
const ML_DSA_PRIVATE_BYTES: usize = 32;
const ML_KEM_PRIVATE_BYTES: usize = 64;

pub(super) fn octet_param(
    key: *const openssl_sys::EVP_PKEY,
    name: &CStr,
) -> Result<Vec<u8>, KeyError> {
    let mut size = 0usize;
    let ok = unsafe {
        openssl_sys::EVP_PKEY_get_octet_string_param(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            0,
            &mut size,
        )
    };
    if ok != 1 {
        return Err(KeyError::OpenSsl(ErrorStack::get()));
    }
    let mut value = vec![0; size];
    let ok = unsafe {
        openssl_sys::EVP_PKEY_get_octet_string_param(
            key,
            name.as_ptr(),
            value.as_mut_ptr(),
            value.len(),
            &mut size,
        )
    };
    if ok != 1 {
        return Err(KeyError::OpenSsl(ErrorStack::get()));
    }
    value.truncate(size);
    Ok(value)
}

fn der_tlv(tag: u8, value: &[u8]) -> Vec<u8> {
    let mut encoded = Vec::with_capacity(value.len() + DER_HEADER_RESERVE);
    encoded.push(tag);
    if value.len() < DER_SHORT_FORM_LIMIT {
        encoded.push(value.len() as u8);
    } else {
        let bytes = value.len().to_be_bytes();
        let first = bytes
            .iter()
            .position(|byte| *byte != 0)
            .unwrap_or(bytes.len() - 1);
        encoded.push(DER_LONG_FORM_FLAG | (bytes.len() - first) as u8);
        encoded.extend_from_slice(&bytes[first..]);
    }
    encoded.extend_from_slice(value);
    encoded
}

fn pem_encode(der: &[u8]) -> Vec<u8> {
    use base64::Engine;
    let encoded = base64::engine::general_purpose::STANDARD.encode(der);
    let mut pem = String::from("-----BEGIN PRIVATE KEY-----\n");
    for line in encoded.as_bytes().chunks(PEM_LINE_CHARS) {
        pem.push_str(std::str::from_utf8(line).expect("base64 is ASCII"));
        pem.push('\n');
    }
    pem.push_str("-----END PRIVATE KEY-----\n");
    pem.into_bytes()
}

/// Node's OpenSSL key encoder serializes seeded PQC private keys using the
/// compact PKCS#8 form whose inner private-key OCTET STRING contains only the
/// seed. OpenSSL 3.5's provider encoder emits seed, public key, and expanded
/// private key instead, so preserve Node's stable PEM/DER representation here.
pub(super) fn pqc_seed_pkcs8(
    key: &PKeyRef<Private>,
    format: Format,
) -> Result<Option<Vec<u8>>, KeyError> {
    let raw = key.as_ptr();
    let Some(algorithm) =
        crypto_provider_facts::key_algorithm_for(raw).filter(|algorithm| algorithm.is_pqc())
    else {
        return Ok(None);
    };
    let Ok(seed) = octet_param(raw, c"seed") else {
        // A private-only key has no seed and uses the provider's canonical
        // private-key representation (Node preserves that form as well).
        return Ok(None);
    };
    let oid = Asn1Object::from_str(algorithm.name()).map_err(KeyError::OpenSsl)?;
    let algorithm_identifier = der_tlv(DER_SEQUENCE, &der_tlv(DER_OID, oid.as_slice()));
    // The ML-DSA PKCS#8 profile marks seed-only material with primitive
    // context-specific tag [0] (0x80), followed by the seed bytes.
    let seed = der_tlv(PQC_SEED_TAG, &seed);
    let private_key = der_tlv(DER_OCTET_STRING, &seed);
    let mut contents = vec![DER_INTEGER, 0x01, 0x00];
    contents.extend_from_slice(&algorithm_identifier);
    contents.extend_from_slice(&private_key);
    let der = der_tlv(DER_SEQUENCE, &contents);
    if format == Format::Der {
        return Ok(Some(der));
    }
    Ok(Some(pem_encode(&der)))
}

fn akp_private_name(descriptor: &KeyAlgorithm) -> &'static CStr {
    if descriptor.family == KeyFamily::SlhDsa {
        c"priv"
    } else {
        c"seed"
    }
}

fn akp_private<'a>(
    jwk: &'a Jwk,
    descriptor: &KeyAlgorithm,
) -> Result<Option<(&'static CStr, &'a [u8])>, KeyError> {
    let private_name = akp_private_name(descriptor);
    jwk.fields
        .get("priv")
        .map(|value| {
            let expected_len = match descriptor.family {
                KeyFamily::MlDsa => Some(ML_DSA_PRIVATE_BYTES),
                KeyFamily::MlKem => Some(ML_KEM_PRIVATE_BYTES),
                KeyFamily::Other
                | KeyFamily::EdDSA
                | KeyFamily::Xdh
                | KeyFamily::SlhDsa => None,
            };
            if expected_len.is_some_and(|len| value.len() != len) {
                return Err(KeyError::InvalidJwk);
            }
            Ok((private_name, value.as_slice()))
        })
        .transpose()
}

pub(super) fn import_akp_jwk(kind: KeyKind, jwk: &Jwk) -> Result<OwnedKey, KeyError> {
    let algorithm = jwk
        .alg
        .as_deref()
        .ok_or(KeyError::UnsupportedJwkAlgorithm)?;
    let descriptor = crypto_provider_facts::key_algorithm(algorithm)
        .filter(|algorithm| algorithm.is_pqc())
        .ok_or(KeyError::UnsupportedJwkAlgorithm)?;
    // AKP `alg` is the canonical OpenSSL algorithm identifier. Lower-case
    // aliases are accepted by key-type lookup, but Node rejects them in JWKs.
    if algorithm != descriptor.name() {
        return Err(KeyError::UnsupportedJwkAlgorithm);
    }
    let public = jwk
        .fields
        .get("pub")
        .map(Vec::as_slice)
        .ok_or(KeyError::InvalidJwk)?;
    let expected_public_len = descriptor.raw_public_len;
    if expected_public_len.is_some_and(|len| public.len() != len) {
        return Err(KeyError::InvalidJwk);
    }
    let private = akp_private(jwk, descriptor)?;
    let imported =
        import_akp_params(algorithm, Some(public), private, kind).map_err(|error| match error {
            KeyError::OpenSsl(_) => KeyError::InvalidJwk,
            error => error,
        })?;
    if private.is_some() && octet_param(imported.raw(), c"pub")? != public {
        return Err(KeyError::InvalidJwk);
    }
    Ok(imported)
}

fn push_octet(bld: *mut openssl_sys::OSSL_PARAM_BLD, name: &CStr, value: &[u8]) -> bool {
    let pushed = unsafe {
        openssl_sys::OSSL_PARAM_BLD_push_octet_string(
            bld,
            name.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
        )
    };
    pushed == 1
}

/// Pushes the public and private octet params; false when any push fails,
/// in which case the later pushes are skipped.
fn push_octets(
    bld: *mut openssl_sys::OSSL_PARAM_BLD,
    public: Option<&[u8]>,
    private: Option<(&CStr, &[u8])>,
) -> bool {
    let pushed_public = public.is_none_or(|public| push_octet(bld, c"pub", public));
    pushed_public && private.is_none_or(|(name, private)| push_octet(bld, name, private))
}

/// Builds a key from its OSSL params; every temporary object is freed here.
fn fromdata_key(
    bld: *mut openssl_sys::OSSL_PARAM_BLD,
    name: &CStr,
    kind: KeyKind,
    public: Option<&[u8]>,
    private: Option<(&CStr, &[u8])>,
    pkey: &mut *mut openssl_sys::EVP_PKEY,
) -> bool {
    let mut params = std::ptr::null_mut();
    let mut ctx = std::ptr::null_mut();
    let selection = if kind == KeyKind::Private {
        openssl_sys::EVP_PKEY_KEYPAIR
    } else {
        openssl_sys::EVP_PKEY_PUBLIC_KEY
    };
    let ok = push_octets(bld, public, private)
        && unsafe {
            params = openssl_sys::OSSL_PARAM_BLD_to_param(bld);
            !params.is_null()
        }
        && unsafe {
            ctx = openssl_sys::EVP_PKEY_CTX_new_from_name(
                std::ptr::null_mut(),
                name.as_ptr(),
                std::ptr::null(),
            );
            !ctx.is_null()
        }
        && unsafe { openssl_sys::EVP_PKEY_fromdata_init(ctx) } == 1
        && unsafe { openssl_sys::EVP_PKEY_fromdata(ctx, pkey, selection, params) } == 1;
    free_fromdata_handles(bld, params, ctx);
    ok
}

fn free_fromdata_handles(
    bld: *mut openssl_sys::OSSL_PARAM_BLD,
    params: *mut openssl_sys::OSSL_PARAM,
    ctx: *mut openssl_sys::EVP_PKEY_CTX,
) {
    unsafe {
        if !ctx.is_null() {
            openssl_sys::EVP_PKEY_CTX_free(ctx);
        }
        if !params.is_null() {
            openssl_sys::OSSL_PARAM_free(params);
        }
        openssl_sys::OSSL_PARAM_BLD_free(bld);
    }
}

pub(super) fn import_akp_params(
    algorithm: &str,
    public: Option<&[u8]>,
    private: Option<(&CStr, &[u8])>,
    kind: KeyKind,
) -> Result<OwnedKey, KeyError> {
    let descriptor = crypto_provider_facts::key_algorithm(algorithm)
        .filter(|algorithm| algorithm.is_pqc())
        .ok_or(KeyError::InvalidJwk)?;
    let name = CString::new(descriptor.name()).map_err(|_| KeyError::InvalidJwk)?;
    if kind == KeyKind::Private && private.is_none() {
        return Err(KeyError::InvalidJwk);
    }
    let bld = unsafe { openssl_sys::OSSL_PARAM_BLD_new() };
    if bld.is_null() {
        return Err(KeyError::OpenSsl(ErrorStack::get()));
    }
    let mut pkey = std::ptr::null_mut();
    ensure(!(!fromdata_key(bld, &name, kind, public, private, &mut pkey) || pkey.is_null()), || KeyError::OpenSsl(ErrorStack::get()))?;
    Ok(if kind == KeyKind::Private {
        OwnedKey::Private(unsafe { PKey::from_ptr(pkey) })
    } else {
        OwnedKey::Public(unsafe { PKey::from_ptr(pkey) })
    })
}
