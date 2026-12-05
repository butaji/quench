//! `Certificate`'s SPKAC helpers: `verifySpkac`, `exportPublicKey` and `exportChallenge`.

use super::*;
use crate::modules::crypto_node::{binary_like, buffer, construct_if_called};

/// `NETSCAPE_SPKI` and `NETSCAPE_SPKAC`'s leading members, from openssl/x509.h.
#[repr(C)]
struct Spki {
    spkac: *mut Spkac,
}

#[repr(C)]
struct Spkac {
    public_key: *mut std::ffi::c_void,
    challenge: *mut openssl_sys::ASN1_STRING,
}

unsafe extern "C" {
    fn NETSCAPE_SPKI_b64_decode(
        text: *const std::ffi::c_char,
        length: std::ffi::c_int,
    ) -> *mut Spki;
    fn NETSCAPE_SPKI_free(spki: *mut Spki);
    fn NETSCAPE_SPKI_get_pubkey(spki: *mut Spki) -> *mut openssl_sys::EVP_PKEY;
    fn NETSCAPE_SPKI_verify(spki: *mut Spki, key: *mut openssl_sys::EVP_PKEY) -> std::ffi::c_int;
}

/// A decoded SPKAC, freed on drop.
struct DecodedSpkac(*mut Spki);

impl Drop for DecodedSpkac {
    fn drop(&mut self) {
        // SAFETY: the pointer came from NETSCAPE_SPKI_b64_decode and is freed once.
        unsafe { NETSCAPE_SPKI_free(self.0) }
    }
}

fn decode_spkac(c: &mut Context<'_>, args: &[RootId]) -> Result<Option<DecodedSpkac>, RootedError> {
    let (spkac, encoding) = (arg(c, args, 0), arg(c, args, 1));
    let bytes = binary_like(c, spkac, "spkac", encoding)?;
    let text = bytes.trim_ascii();
    let Ok(length) = std::ffi::c_int::try_from(text.len()) else {
        return Ok(None);
    };
    let _errors = crate::modules::crypto_provider_facts::ErrorScope::new();
    // SAFETY: the decoder reads `length` bytes of `text`.
    let spki = unsafe { NETSCAPE_SPKI_b64_decode(text.as_ptr().cast(), length) };
    Ok((!spki.is_null()).then_some(DecodedSpkac(spki)))
}

fn spkac_public_key(spkac: &DecodedSpkac) -> Option<openssl::pkey::PKey<openssl::pkey::Public>> {
    // SAFETY: the SPKI is live; the returned key is a new reference the PKey owns.
    let key = unsafe { NETSCAPE_SPKI_get_pubkey(spkac.0) };
    (!key.is_null()).then(|| unsafe {
        <openssl::pkey::PKey<openssl::pkey::Public> as foreign_types::ForeignType>::from_ptr(key)
    })
}

/// `new Certificate()` (callable without `new`).
pub(crate) fn certificate_constructor(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Outcome {
    if let Some(instance) = construct_if_called(c, this, Class::Certificate, args)? {
        return Ok(instance);
    }
    Ok(c.undefined())
}

/// `Certificate.verifySpkac(spkac[, encoding])`.
pub(crate) fn verify_spkac(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let verified = decode_spkac(c, args)?.is_some_and(|spkac| {
        spkac_public_key(&spkac).is_some_and(|key| {
            // SAFETY: both the SPKI and the key are live.
            (unsafe { NETSCAPE_SPKI_verify(spkac.0, key.as_ptr()) }) > 0
        })
    });
    Ok(c.boolean(verified))
}

/// `Certificate.exportPublicKey(spkac[, encoding])`: the key as PEM, or `''`.
pub(crate) fn spkac_public_key_pem(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let pem = decode_spkac(c, args)?
        .and_then(|spkac| spkac_public_key(&spkac))
        .and_then(|key| key.public_key_to_pem().ok());
    match pem {
        Some(pem) => buffer(c, pem),
        None => Ok(c.string_rooted("")),
    }
}

/// `Certificate.exportChallenge(spkac[, encoding])`: the challenge, or `''`.
pub(crate) fn spkac_challenge(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let challenge = decode_spkac(c, args)?.and_then(|spkac| {
        // SAFETY: a decoded SPKI has an SPKAC whose challenge is an ASN1 string or null.
        unsafe {
            let spkac = (*spkac.0).spkac;
            if spkac.is_null() || (*spkac).challenge.is_null() {
                return None;
            }
            let challenge = (*spkac).challenge;
            let data = openssl_sys::ASN1_STRING_get0_data(challenge);
            let length = openssl_sys::ASN1_STRING_length(challenge) as usize;
            Some(std::slice::from_raw_parts(data, length).to_vec())
        }
    });
    match challenge {
        Some(bytes) => buffer(c, bytes),
        None => Ok(c.string_rooted("")),
    }
}

/// Defines the SPKAC methods: assigned on `Certificate`'s prototype and, as statics, on its constructor.
pub(super) fn define_members(
    c: &mut Context<'_>,
    constructor: RootId,
    prototype: RootId,
) -> Result<(), RootedError> {
    let spkac = [
        (
            "verifySpkac",
            crate::host::shared_vm::marked_operation!("cryptoSpkacVerify"),
        ),
        (
            "exportPublicKey",
            crate::host::shared_vm::marked_operation!("cryptoSpkacExportPublicKey"),
        ),
        (
            "exportChallenge",
            crate::host::shared_vm::marked_operation!("cryptoSpkacExportChallenge"),
        ),
    ];
    define_methods(c, prototype, &spkac, Members::Assigned)?;
    let mut statics = spkac;
    statics.reverse();
    define_methods(c, constructor, &statics, Members::Assigned)
}
