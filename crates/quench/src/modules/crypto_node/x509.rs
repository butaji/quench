//! `X509Certificate`.

#[path = "x509/checks.rs"]
mod checks;
#[path = "x509/spkac.rs"]
mod spkac;

pub(crate) use checks::{check_email, check_host, check_ip, check_issued};
pub(crate) use spkac::{
    certificate_constructor, spkac_challenge, spkac_public_key_pem, verify_spkac,
};

use super::errors::{self, CryptoError};
use super::{attach, define_methods, with_native, Class, Members, Native};
use crate::modules::js::{arg, get, Context, Outcome};
use crate::modules::tls_shared_vm::certificate;
use foreign_types::ForeignTypeRef;
use openssl::hash::MessageDigest;
use openssl::x509::{X509Ref, X509};
use quench_runtime::{RootId, RootedError};

unsafe extern "C" {
    fn X509_check_private_key(
        certificate: *const openssl_sys::X509,
        key: *const openssl_sys::EVP_PKEY,
    ) -> std::ffi::c_int;
}

/// Room for one dotted OID's text.
const OID_TEXT_BYTES: usize = 128;

/// A parsed certificate.
pub(crate) struct Certificate(X509);

/// `new X509Certificate(buffer)`: PEM or DER.
pub(crate) fn constructor(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let buffer = arg(c, args, 0);
    let bytes = if super::is_string(c, buffer) {
        let undefined = c.undefined();
        super::string_bytes(c, buffer, undefined)?
    } else if super::is_view(c, buffer)? {
        super::buffer_bytes(c, buffer).unwrap_or_default()
    } else {
        return Err(errors::invalid_type(
            c,
            buffer,
            "buffer",
            super::accepts::DATA,
        ));
    };
    let parsed = if bytes.trim_ascii_start().starts_with(b"-----") {
        X509::from_pem(&bytes)
    } else {
        X509::from_der(&bytes).or_else(|_| X509::from_pem(&bytes))
    };
    let certificate = parsed.map_err(|stack| errors::openssl(c, stack))?;
    attach(c, this, Native::Certificate(Certificate(certificate)))?;
    Ok(c.undefined())
}

/// The private slot holding a peer certificate's issuer, which only a TLS chain knows.
fn issuer_slot(c: &mut Context<'_>) -> Outcome {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0x509:issuer", |c| {
        Ok(c.private_symbol_rooted(Some("issuerCertificate")))
    })
}

/// Link `certificate` to the `X509Certificate` of its issuer (`issuerCertificate`).
pub(crate) fn set_issuer(
    c: &mut Context<'_>,
    certificate: RootId,
    issuer: RootId,
) -> Result<(), RootedError> {
    let slot = issuer_slot(c)?;
    c.define_data_property_rooted(certificate, slot, issuer, false, false, false)?;
    Ok(())
}

fn certificate(c: &mut Context<'_>, this: RootId) -> Result<X509, RootedError> {
    let found = with_native(c, this, |native| match native {
        Native::Certificate(Certificate(certificate)) => Some(certificate.clone()),
        Native::Cipher(..)
        | Native::Signer(..)
        | Native::Key(..)
        | Native::Ecdh(..)
        | Native::DiffieHellman(..)
        | Native::Certificate(..)
        | Native::CryptoKey(..) => None,
    })?;
    found
        .flatten()
        .ok_or_else(|| errors::throw(c, CryptoError::InvalidThis("X509Certificate")))
}

fn text(c: &mut Context<'_>, value: Result<String, openssl::error::ErrorStack>) -> Outcome {
    match value {
        Ok(text) => Ok(c.string_rooted(&text)),
        Err(stack) => Err(errors::openssl(c, stack)),
    }
}

fn fingerprint(
    certificate: &X509Ref,
    digest: MessageDigest,
) -> Result<String, openssl::error::ErrorStack> {
    let bytes = certificate.digest(digest)?;
    Ok(bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(":"))
}

/// A member of the legacy object (`subjectaltname`, `infoaccess`, `ca`).
fn legacy_member(c: &mut Context<'_>, certificate: &X509Ref, name: &str) -> Outcome {
    let legacy = certificate::legacy(c, certificate)?;
    get(c, legacy, name)
}

/// The certificate's validity bound as a `Date`.
fn date(c: &mut Context<'_>, text: String) -> Outcome {
    let global = c.global_root()?;
    let constructor = get(c, global, "Date")?;
    let text = c.string_rooted(&text);
    c.construct_rooted(constructor, constructor, &[text])
}

/// A getter's body: the value of one field of `cert`, read through `this`.
type Getter = fn(&mut Context<'_>, RootId, &X509Ref) -> Outcome;

/// The getters, in the order their prototype accessors are defined; `ca` is last.
const FIELDS: [(&str, Getter); 17] = [
    ("subject", |c, _, cert| {
        text(c, certificate::multiline_name(cert.subject_name()))
    }),
    ("subjectAltName", |c, _, cert| {
        legacy_member(c, cert, "subjectaltname")
    }),
    ("issuer", |c, _, cert| {
        text(c, certificate::multiline_name(cert.issuer_name()))
    }),
    ("issuerCertificate", |c, this, _| {
        let slot = issuer_slot(c)?;
        c.get_property_rooted(this, slot)
    }),
    ("infoAccess", |c, _, cert| {
        legacy_member(c, cert, "infoaccess")
    }),
    ("validFrom", |c, _, cert| {
        Ok(c.string_rooted(&cert.not_before().to_string()))
    }),
    ("validTo", |c, _, cert| {
        Ok(c.string_rooted(&cert.not_after().to_string()))
    }),
    ("validFromDate", |c, _, cert| {
        date(c, cert.not_before().to_string())
    }),
    ("validToDate", |c, _, cert| {
        date(c, cert.not_after().to_string())
    }),
    ("fingerprint", |c, _, cert| {
        text(c, fingerprint(cert, MessageDigest::sha1()))
    }),
    ("fingerprint256", |c, _, cert| {
        text(c, fingerprint(cert, MessageDigest::sha256()))
    }),
    ("fingerprint512", |c, _, cert| {
        text(c, fingerprint(cert, MessageDigest::sha512()))
    }),
    ("keyUsage", |c, _, cert| key_usage(c, cert)),
    ("serialNumber", |c, _, cert| {
        text(
            c,
            cert.serial_number()
                .to_bn()
                .and_then(|number| number.to_hex_str().map(|text| text.to_string())),
        )
    }),
    ("raw", |c, _, cert| raw_der(c, cert)),
    ("publicKey", |c, _, cert| public_key_object(c, cert)),
    ("ca", |c, _, cert| ca_flag(c, cert)),
];

/// Where `ca` falls among the prototype's members: after `toJSON`.
const CA_FIELD: usize = 16;

/// One getter: the field its data names.
pub(crate) fn field(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let index = c.host_function_data()?;
    let index = c.to_number(index)? as usize;
    let cert = certificate(c, this)?;
    (FIELDS[index].1)(c, this, &cert)
}

fn raw_der(c: &mut Context<'_>, cert: &X509Ref) -> Outcome {
    let der = cert.to_der().map_err(|stack| errors::openssl(c, stack))?;
    super::buffer(c, der)
}

fn public_key_object(c: &mut Context<'_>, cert: &X509Ref) -> Outcome {
    let key = cert
        .public_key()
        .map_err(|stack| errors::openssl(c, stack))?;
    let key = crate::modules::crypto_asymmetric::OwnedKey::Public(key);
    super::keys::key_object(c, std::sync::Arc::new(super::keys::Key::Asymmetric(key)))
}

/// `ca`: whether the legacy object reports a CA certificate.
fn ca_flag(c: &mut Context<'_>, cert: &X509Ref) -> Outcome {
    let ca = legacy_member(c, cert, "ca")?;
    let ca = c.truthy_rooted(ca)?;
    Ok(c.boolean(ca))
}

/// The extended key usage OIDs, or `undefined` without the extension.
fn key_usage(c: &mut Context<'_>, cert: &X509Ref) -> Outcome {
    match extended_key_usages(cert) {
        Some(values) => super::string_array(c, &values),
        None => Ok(c.undefined()),
    }
}

/// The dotted text of one object identifier, or `None` when OpenSSL cannot render it.
fn oid_text(object: *const openssl_sys::ASN1_OBJECT) -> Option<String> {
    let mut buffer = [0 as std::ffi::c_char; OID_TEXT_BYTES];
    // SAFETY: `object` is a live ASN1_OBJECT and `buffer` holds `buffer.len()` bytes.
    let length =
        unsafe { openssl_sys::OBJ_obj2txt(buffer.as_mut_ptr(), buffer.len() as i32, object, 1) };
    // SAFETY: a positive length means OpenSSL wrote a NUL-terminated string into `buffer`.
    (length > 0).then(|| unsafe {
        std::ffi::CStr::from_ptr(buffer.as_ptr())
            .to_string_lossy()
            .into_owned()
    })
}

/// The dotted extended key usage OIDs of `cert`, or `None` without the extension.
fn extended_key_usages(cert: &X509Ref) -> Option<Vec<String>> {
    // SAFETY: X509_get_ext_d2i returns a fresh owned stack of ASN1_OBJECTs, or null.
    let usages = unsafe {
        openssl_sys::X509_get_ext_d2i(
            cert.as_ptr(),
            openssl_sys::NID_ext_key_usage,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } as *mut openssl_sys::stack_st_ASN1_OBJECT;
    if usages.is_null() {
        return None;
    }
    let mut values = Vec::new();
    // SAFETY: the stack is live until freed below; each element is an ASN1_OBJECT.
    unsafe {
        let count = openssl_sys::OPENSSL_sk_num(usages.cast());
        for index in 0..count {
            let object = openssl_sys::OPENSSL_sk_value(usages.cast(), index)
                as *const openssl_sys::ASN1_OBJECT;
            values.extend(oid_text(object));
        }
        openssl_sys::OPENSSL_sk_pop_free(
            usages.cast(),
            Some(std::mem::transmute::<
                unsafe extern "C" fn(*mut openssl_sys::ASN1_OBJECT),
                unsafe extern "C" fn(*mut std::ffi::c_void),
            >(openssl_sys::ASN1_OBJECT_free)),
        );
    }
    Some(values)
}

/// `toString()`/`toJSON()`: the PEM text.
pub(crate) fn to_string(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let cert = certificate(c, this)?;
    let pem = cert.to_pem().map_err(|stack| errors::openssl(c, stack))?;
    Ok(c.string_rooted(&String::from_utf8_lossy(&pem)))
}

/// `toLegacyObject()`.
pub(crate) fn to_legacy_object(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let cert = certificate(c, this)?;
    certificate::legacy(c, &cert)
}

fn asymmetric(
    c: &mut Context<'_>,
    value: RootId,
    expected: &'static str,
) -> Result<crate::modules::crypto_asymmetric::OwnedKey, RootedError> {
    let key = super::keys::key_object_key(c, value)?;
    match key
        .as_ref()
        .and_then(|key| key.asymmetric())
        .filter(|_| key.as_ref().is_some_and(|key| key.type_name() == expected))
    {
        Some(owned) => Ok(owned.clone()),
        None => match key {
            Some(key) => Err(errors::throw(
                c,
                CryptoError::InvalidKeyObjectType(key.type_name(), expected),
            )),
            None => Err(errors::invalid_type(
                c,
                value,
                "pkey",
                "an instance of KeyObject",
            )),
        },
    }
}

/// `checkPrivateKey(privateKey)`.
pub(crate) fn check_private_key(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let key = arg(c, args, 0);
    let key = asymmetric(c, key, "private")?;
    let cert = certificate(c, this)?;
    let Some(private) = key.private_ref() else {
        return Ok(c.boolean(false));
    };
    let _errors = crate::modules::crypto_provider_facts::ErrorScope::new();
    // SAFETY: X509_check_private_key reads the live certificate and key.
    let matches = unsafe { X509_check_private_key(cert.as_ptr(), private.as_ptr()) } == 1;
    Ok(c.boolean(matches))
}

/// `verify(publicKey)`.
pub(crate) fn verify(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let key = arg(c, args, 0);
    let key = asymmetric(c, key, "public")?;
    let cert = certificate(c, this)?;
    let _errors = crate::modules::crypto_provider_facts::ErrorScope::new();
    let verified = cert.verify(key.public_ref()).unwrap_or(false);
    Ok(c.boolean(verified))
}

/// Defines the getter for `FIELDS[index]` on `prototype`.
fn define_field(c: &mut Context<'_>, prototype: RootId, index: usize) -> Result<(), RootedError> {
    let name = FIELDS[index].0;
    let data = c.number(index as f64);
    let getter = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("cryptoX509Field"),
        &format!("get {name}"),
        data,
    )?;
    let key = c.string_rooted(name);
    let fields = quench_runtime::DescriptorFields {
        get: Some(getter),
        set: Some(c.undefined()),
        enumerable: Some(false),
        configurable: Some(true),
        ..quench_runtime::DescriptorFields::default()
    };
    c.define_property_fields_rooted(prototype, key, fields)?;
    Ok(())
}

/// The methods `X509Certificate.prototype` declares after its `ca` accessor.
fn define_check_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    define_methods(
        c,
        prototype,
        &[
            (
                "checkHost",
                crate::host::shared_vm::marked_operation!("cryptoX509CheckHostApi"),
            ),
            (
                "checkEmail",
                crate::host::shared_vm::marked_operation!("cryptoX509CheckEmail"),
            ),
            (
                "checkIP",
                crate::host::shared_vm::marked_operation!("cryptoX509CheckIp"),
            ),
            (
                "checkIssued",
                crate::host::shared_vm::marked_operation!("cryptoX509CheckIssued"),
            ),
            (
                "checkPrivateKey",
                crate::host::shared_vm::marked_operation!("cryptoX509CheckPrivateKey"),
            ),
            (
                "verify",
                crate::host::shared_vm::marked_operation!("cryptoX509Verify"),
            ),
            (
                "toLegacyObject",
                crate::host::shared_vm::marked_operation!("cryptoX509ToLegacyObject"),
            ),
        ],
        Members::Declared,
    )
}

/// Defines `Certificate` (the SPKAC constructor) and returns its constructor.
fn define_certificate_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let certificate = c.host_constructor_named(
        crate::host::shared_vm::operation!("cryptoCertificate"),
        "Certificate",
    )?;
    let prototype = get(c, certificate, "prototype")?;
    spkac::define_members(c, certificate, prototype)?;
    Ok(certificate)
}

pub(crate) fn build(c: &mut Context<'_>) -> Result<Vec<(Class, RootId)>, RootedError> {
    let constructor = c.host_constructor_named(
        crate::host::shared_vm::operation!("cryptoX509Constructor"),
        "X509Certificate",
    )?;
    let prototype = get(c, constructor, "prototype")?;
    for index in 0..CA_FIELD {
        define_field(c, prototype, index)?;
    }
    define_methods(
        c,
        prototype,
        &[
            (
                "toString",
                crate::host::shared_vm::marked_operation!("cryptoX509ToString"),
            ),
            (
                "toJSON",
                crate::host::shared_vm::marked_operation!("cryptoX509ToString"),
            ),
        ],
        Members::Declared,
    )?;
    define_field(c, prototype, CA_FIELD)?;
    define_check_methods(c, prototype)?;
    let certificate = define_certificate_class(c)?;
    Ok(vec![
        (Class::X509Certificate, constructor),
        (Class::Certificate, certificate),
    ])
}
