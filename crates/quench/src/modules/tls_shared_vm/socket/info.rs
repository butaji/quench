//! TLS session queries behind `getTLS*`-style accessors, materialized as guest values.
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::THIRD_ARGUMENT;

unsafe extern "C" {
    fn SSL_SESSION_get0_ticket(
        session: *const openssl_sys::SSL_SESSION,
        ticket: *mut *const u8,
        length: *mut usize,
    );
}

/// A queried TLS value, before it is materialized as a guest value.
enum Info {
    Text(String),
    Bool(bool),
    Cipher(Option<(String, String, String)>),
    Certificate(Option<openssl::x509::X509>),
    PeerCertificate(
        Option<openssl::x509::X509>,
        Option<Vec<openssl::x509::X509>>,
    ),
    Session(Option<Vec<u8>>),
    Ticket(Option<Vec<u8>>),
    Verification(i32, String),
}

pub(crate) fn info(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = physical_owner(context, args[0])?;
    let session = super::super::sessions::owner(context, args[0])?;
    let name = context.to_string(args[1])?;
    let shared = node_state(context);
    let detailed = args
        .get(THIRD_ARGUMENT)
        .and_then(|root| context.rooted_value(*root))
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let value = {
        let state = shared.borrow();
        let ssl = socket
            .and_then(|id| crate::modules::net_shared_vm::tls_info(&state.tcp, id))
            .or_else(|| {
                state.modules.tls_contexts.sessions.entries[session]
                    .pending
                    .as_ref()
                    .map(|pending| pending.ssl.as_ref())
            });
        let Some(ssl) = ssl else {
            return Ok(context.null());
        };
        query(ssl, &name, detailed)?
    };
    materialize(context, value)
}

fn query(ssl: &openssl::ssl::SslRef, name: &str, detailed: bool) -> Result<Info, RootedError> {
    Ok(match name {
        "protocol" => Info::Text(ssl.version_str().to_owned()),
        "sessionReused" => Info::Bool(ssl.session_reused()),
        "cipher" => Info::Cipher(ssl.current_cipher().map(|cipher| {
            (
                cipher.name().to_owned(),
                cipher
                    .standard_name()
                    .unwrap_or_else(|| cipher.name())
                    .to_owned(),
                cipher.version().to_owned(),
            )
        })),
        "session" => Info::Session(
            ssl.session()
                .map(|session| session.to_der())
                .transpose()
                .map_err(|error| RootedError::host(format!("serialize TLS session: {error}")))?,
        ),
        "ticket" => Info::Ticket(ticket(ssl)),
        "verifyError" => Info::Verification(
            ssl.verify_result().as_raw(),
            ssl.verify_result().error_string().to_owned(),
        ),
        "peerCertificate" => {
            Info::PeerCertificate(ssl.peer_certificate(), detailed.then(|| peer_chain(ssl)))
        }
        "certificate" => {
            Info::Certificate(ssl.certificate().map(|certificate| certificate.to_owned()))
        }
        _ => return Err(RootedError::host("TLS session query is not implemented")),
    })
}

/// The resumption ticket of the session, copied out of OpenSSL's borrow.
fn ticket(ssl: &openssl::ssl::SslRef) -> Option<Vec<u8>> {
    ssl.session().and_then(|session| {
        let mut ticket = std::ptr::null();
        let mut length = 0;
        // SAFETY: OpenSSL keeps the returned ticket borrowed from the
        // live SslSession; copy it before dropping that owner.
        unsafe {
            SSL_SESSION_get0_ticket(session.as_ptr().cast(), &mut ticket, &mut length);
        }
        (!ticket.is_null() && length != 0)
            .then(|| unsafe { std::slice::from_raw_parts(ticket, length).to_vec() })
    })
}

/// The peer's chain, with OpenSSL's verified path appended.
fn peer_chain(ssl: &openssl::ssl::SslRef) -> Vec<openssl::x509::X509> {
    let mut chain: Vec<openssl::x509::X509> = ssl
        .peer_cert_chain()
        .map(|chain| chain.iter().map(|cert| cert.to_owned()).collect())
        .unwrap_or_default();
    // The peer-supplied chain omits certificates completed
    // from the local trust store. Node exposes those too in
    // the detailed legacy certificate projection, so append
    // OpenSSL's verified path; the projection below removes
    // duplicates by DER identity.
    if let Some(verified) = ssl.verified_chain() {
        chain.extend(verified.iter().map(|cert| cert.to_owned()));
    }
    chain
}

fn materialize(context: &mut NativeContext<'_>, value: Info) -> Result<RootId, RootedError> {
    match value {
        Info::Text(text) => Ok(context.string_rooted(&text)),
        Info::Bool(value) => Ok(context.boolean(value)),
        Info::Cipher(cipher) => cipher_value(context, cipher),
        Info::Certificate(cert) => certificate_value(context, cert),
        Info::PeerCertificate(cert, chain) => peer_value(context, cert, chain),
        Info::Session(None) => Ok(context.null()),
        Info::Session(Some(bytes)) => session_buffer(context, &bytes),
        Info::Ticket(Some(bytes)) => session_buffer(context, &bytes),
        Info::Ticket(None) => Ok(context.undefined()),
        Info::Verification(code, reason) => verification_value(context, code, &reason),
    }
}

fn cipher_value(
    context: &mut NativeContext<'_>,
    cipher: Option<(String, String, String)>,
) -> Result<RootId, RootedError> {
    match cipher {
        None => Ok(context.null()),
        Some((name, standard_name, version)) => {
            cipher_object(context, &name, &standard_name, &version)
        }
    }
}

fn verification_value(
    context: &mut NativeContext<'_>,
    code: i32,
    reason: &str,
) -> Result<RootId, RootedError> {
    if code == openssl_sys::X509_V_OK {
        return Ok(context.null());
    }
    verify_error(context, code, reason)
}

fn certificate_value(
    context: &mut NativeContext<'_>,
    cert: Option<openssl::x509::X509>,
) -> Result<RootId, RootedError> {
    match cert {
        None => context.object_rooted(),
        Some(cert) => super::super::certificate::legacy(context, &cert),
    }
}

fn peer_value(
    context: &mut NativeContext<'_>,
    cert: Option<openssl::x509::X509>,
    chain: Option<Vec<openssl::x509::X509>>,
) -> Result<RootId, RootedError> {
    match (cert, chain) {
        (None, _) => context.object_rooted(),
        (Some(cert), None) => super::super::certificate::legacy(context, &cert),
        (Some(cert), Some(chain)) => peer_certificate_object(context, &cert, chain),
    }
}

fn cipher_object(
    context: &mut NativeContext<'_>,
    name: &str,
    standard_name: &str,
    version: &str,
) -> Result<RootId, RootedError> {
    let object = context.object_rooted()?;
    let name_value = context.string_rooted(name);
    set(context, object, "name", name_value)?;
    let standard_value = context.string_rooted(standard_name);
    set(context, object, "standardName", standard_value)?;
    let version_value = context.string_rooted(version);
    set(context, object, "version", version_value)?;
    Ok(object)
}

/// The leaf projection linked to its issuers, each DER identity appearing once.
fn peer_certificate_object(
    context: &mut NativeContext<'_>,
    cert: &openssl::x509::X509,
    chain: Vec<openssl::x509::X509>,
) -> Result<RootId, RootedError> {
    let leaf_der = cert
        .to_der()
        .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    let leaf = super::super::certificate::legacy(context, cert)?;
    let mut child = leaf;
    let mut seen = vec![leaf_der];
    for issuer in chain {
        let der = issuer
            .to_der()
            .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
        if seen.contains(&der) {
            continue;
        }
        seen.push(der);
        let issuer_object = super::super::certificate::legacy(context, &issuer)?;
        define_issuer(context, child, issuer_object)?;
        child = issuer_object;
    }
    // Node closes a self-signed peer chain with a circular link to
    // the leaf, which makes detailed certificate inspection
    // consistent with its toLegacyObject() projection.
    if super::super::certificate::multiline_name(cert.subject_name()).ok()
        == super::super::certificate::multiline_name(cert.issuer_name()).ok()
        && !context.has_own_property_rooted(leaf, "issuerCertificate")?
    {
        define_issuer(context, leaf, leaf)?;
    }
    Ok(leaf)
}

/// Defines `issuerCertificate` on `certificate` as `issuer`.
pub(super) fn define_issuer(
    context: &mut NativeContext<'_>,
    certificate: RootId,
    issuer: RootId,
) -> Result<(), RootedError> {
    let key = context.string_rooted("issuerCertificate");
    install_members(
        context,
        certificate,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[issuer],
    )
    .map_err(|_| RootedError::host("Cannot define TLS issuer certificate property"))
}
