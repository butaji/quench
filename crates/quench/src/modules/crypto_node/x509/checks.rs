//! `X509Certificate`'s name checks: `checkHost`, `checkEmail`, `checkIP` and `checkIssued`.

use super::*;
use crate::modules::crypto_node::{object_argument, string_argument};
use crate::modules::js::is_undefined;

/// `X509_CHECK_FLAG_*` for `checkHost`'s `subject` option, from openssl/x509v3.h.
const CHECK_FLAG_ALWAYS_CHECK_SUBJECT: u32 = 0x1;
const CHECK_FLAG_NEVER_CHECK_SUBJECT: u32 = 0x20;
const CHECK_FLAG_NO_WILDCARDS: u32 = 0x2;
const CHECK_FLAG_NO_PARTIAL_WILDCARDS: u32 = 0x4;
const CHECK_FLAG_MULTI_LABEL_WILDCARDS: u32 = 0x8;
const CHECK_FLAG_SINGLE_LABEL_SUBDOMAINS: u32 = 0x10;

/// `checkHost`'s boolean options: the option, the flag it sets, and the value that sets it.
const BOOLEAN_CHECK_OPTIONS: [(&str, u32, bool); 4] = [
    ("wildcards", CHECK_FLAG_NO_WILDCARDS, false),
    ("partialWildcards", CHECK_FLAG_NO_PARTIAL_WILDCARDS, false),
    (
        "multiLabelWildcards",
        CHECK_FLAG_MULTI_LABEL_WILDCARDS,
        true,
    ),
    (
        "singleLabelSubdomains",
        CHECK_FLAG_SINGLE_LABEL_SUBDOMAINS,
        true,
    ),
];

/// The flag `checkHost`'s `subject` option selects.
fn subject_flag(c: &mut Context<'_>, subject: RootId) -> Result<u32, RootedError> {
    match c.string_text(subject)?.as_deref() {
        _ if is_undefined(c, subject) => Ok(0),
        Some("default") => Ok(0),
        Some("always") => Ok(CHECK_FLAG_ALWAYS_CHECK_SUBJECT),
        Some("never") => Ok(CHECK_FLAG_NEVER_CHECK_SUBJECT),
        _ => Err(errors::invalid_value(
            c,
            subject,
            "options.subject",
            "must be one of: 'default', 'always', 'never'",
        )),
    }
}

/// The `flag` a boolean option sets when its value is `when`; 0 when absent or otherwise.
fn boolean_flag(
    c: &mut Context<'_>,
    options: RootId,
    name: &str,
    flag: u32,
    when: bool,
) -> Result<u32, RootedError> {
    let value = get(c, options, name)?;
    if is_undefined(c, value) {
        return Ok(0);
    }
    if c.value_type_rooted(value) != Some(quench_runtime::ValueType::Boolean) {
        return Err(errors::invalid_type(
            c,
            value,
            &format!("options.{name}"),
            "of type boolean",
        ));
    }
    Ok(if c.truthy_rooted(value)? == when {
        flag
    } else {
        0
    })
}

/// `checkHost`'s flags from its options.
fn check_flags(c: &mut Context<'_>, options: RootId) -> Result<u32, RootedError> {
    if is_undefined(c, options) {
        return Ok(0);
    }
    object_argument(c, options, "options")?;
    let subject = get(c, options, "subject")?;
    let mut flags = subject_flag(c, subject)?;
    for (name, flag, when) in BOOLEAN_CHECK_OPTIONS {
        flags |= boolean_flag(c, options, name, flag, when)?;
    }
    Ok(flags)
}

/// The kinds of name a certificate is checked against.
#[derive(Clone, Copy)]
enum Check {
    Host,
    Email,
    Ip,
}

/// `X509_check_host`: the peer name the certificate presents for `host`, if it matches.
fn host_match(cert: &X509Ref, host: &str, flags: u32) -> Option<String> {
    let mut peer = std::ptr::null_mut();
    // SAFETY: the certificate and host are live for the call; `peer` receives an owned name or null.
    unsafe {
        let result = openssl_sys::X509_check_host(
            cert.as_ptr(),
            host.as_ptr().cast(),
            host.len(),
            flags,
            &mut peer,
        );
        let peer_name = (!peer.is_null()).then(|| {
            std::ffi::CStr::from_ptr(peer)
                .to_string_lossy()
                .into_owned()
        });
        if !peer.is_null() {
            openssl_sys::OPENSSL_free(peer.cast());
        }
        (result == 1).then(|| peer_name.unwrap_or_else(|| host.to_owned()))
    }
}

/// The name `cert` matches for `text` under `kind`'s OpenSSL check, if any.
fn matched_name(cert: &X509Ref, kind: Check, text: &str, flags: u32) -> Option<String> {
    match kind {
        Check::Host => host_match(cert, text, flags),
        // SAFETY: each check reads the live certificate and the given text.
        Check::Email => (unsafe {
            openssl_sys::X509_check_email(cert.as_ptr(), text.as_ptr().cast(), text.len(), flags)
        } == 1)
            .then(|| text.to_owned()),
        Check::Ip => {
            let address = std::ffi::CString::new(text).unwrap_or_default();
            // SAFETY: the certificate and the NUL-terminated address are live for the call.
            (unsafe { openssl_sys::X509_check_ip_asc(cert.as_ptr(), address.as_ptr(), flags) } == 1)
                .then(|| text.to_owned())
        }
    }
}

fn check(c: &mut Context<'_>, this: RootId, args: &[RootId], kind: Check) -> Outcome {
    let (name, options) = (arg(c, args, 0), arg(c, args, 1));
    let argument = match kind {
        Check::Ip => "ip",
        Check::Email => "email",
        Check::Host => "name",
    };
    let text = string_argument(c, name, argument)?;
    let flags = match kind {
        Check::Ip => 0,
        Check::Host
        | Check::Email => check_flags(c, options)?,
    };
    let cert = certificate(c, this)?;
    match matched_name(&cert, kind, &text, flags) {
        Some(name) => Ok(c.string_rooted(&name)),
        None => Ok(c.undefined()),
    }
}

/// `checkHost(name[, options])`.
pub(crate) fn check_host(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    check(c, this, args, Check::Host)
}

/// `checkEmail(email[, options])`.
pub(crate) fn check_email(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    check(c, this, args, Check::Email)
}

/// `checkIP(ip)`.
pub(crate) fn check_ip(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    check(c, this, args, Check::Ip)
}

/// `checkIssued(otherCert)`.
pub(crate) fn check_issued(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let other = arg(c, args, 0);
    let cert = certificate(c, this)?;
    let Some(issuer) = with_native(c, other, |native| match native {
        Native::Certificate(Certificate(certificate)) => Some(certificate.clone()),
        Native::Cipher(..)
        | Native::Signer(..)
        | Native::Key(..)
        | Native::Ecdh(..)
        | Native::DiffieHellman(..)
        | Native::Certificate(..)
        | Native::CryptoKey(..) => None,
    })?
    .flatten() else {
        return Err(errors::invalid_type(
            c,
            other,
            "otherCert",
            "an instance of X509Certificate",
        ));
    };
    let issued = issuer.issued(&cert) == openssl::x509::X509VerifyResult::OK;
    Ok(c.boolean(issued))
}
