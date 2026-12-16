//! The ALPN, SNI, session and keylog callbacks every SSL context installs.
use super::*;
use openssl::ssl::{SniError, SslContextBuilder, SslContextRef, SslRef};

/// The ex data slots the callbacks read and write on each SSL.
pub(super) struct Indices {
    server_names: openssl::ex_data::Index<Ssl, ServerNames>,
    peer_servername: openssl::ex_data::Index<Ssl, String>,
    alpn_protocols: openssl::ex_data::Index<Ssl, AlpnProtocols>,
}

pub(super) fn indices(context: &mut NativeContext<'_>) -> Result<Indices, RootedError> {
    Ok(Indices {
        server_names: *server_names_index()
            .map_err(|error| super::super::parser_error(context, error))?,
        peer_servername: *peer_servername_index()
            .map_err(|error| super::super::parser_error(context, error))?,
        alpn_protocols: *alpn_protocols_index()
            .map_err(|error| super::super::parser_error(context, error))?,
    })
}

/// Installs the callbacks that read the SSL's ex data, and records session and keylog events.
pub(super) fn install_callbacks(configuration: &mut SslContextBuilder, indices: Indices) {
    let Indices {
        server_names,
        peer_servername,
        alpn_protocols,
    } = indices;
    configuration.set_alpn_select_callback(move |ssl, client| {
        let Some(server) = ssl.ex_data(alpn_protocols) else {
            return Err(openssl::ssl::AlpnError::NOACK);
        };
        select_alpn_protocol(server, client)
    });
    configuration.set_servername_callback(move |ssl, _alert| {
        select_servername(ssl, server_names, peer_servername)
    });
    configuration.set_new_session_callback(|ssl, session| {
        if ssl.is_server() {
            return;
        }
        if let Ok(der) = session.to_der() {
            with_announcements(ssl, |announcements| announcements.sessions.push(der));
        }
    });
    configuration.set_keylog_callback(|ssl, line| {
        with_announcements(ssl, |announcements| {
            if let Some(keylog) = announcements.keylog.peek_mut() {
                // Node's key log lines end with their newline.
                keylog.push(format!("{line}\n").into_bytes());
            }
        });
    });
}

/// Switches to the first registered SNI context matching the requested name, if any.
fn select_servername(
    ssl: &mut SslRef,
    server_names: openssl::ex_data::Index<Ssl, ServerNames>,
    peer_servername: openssl::ex_data::Index<Ssl, String>,
) -> Result<(), SniError> {
    let Some(hostname) = ssl.servername(NameType::HOST_NAME).map(str::to_owned) else {
        return Ok(());
    };
    let pointer = ssl.ex_data(server_names).and_then(|contexts| {
        contexts
            .iter()
            .rev()
            .find(|(pattern, _)| hostname_matches(pattern, &hostname))
            .map(|(_, pointer)| *pointer)
    });
    if let Some(pointer) = pointer {
        switch_context(ssl, pointer)?;
    }
    ssl.set_ex_data(peer_servername, hostname);
    Ok(())
}

/// Moves the SSL to a registered secure context and adopts its verification store.
fn switch_context(ssl: &mut SslRef, pointer: usize) -> Result<(), SniError> {
    // Server._contexts strongly retains each SecureContext;
    // the registry-owned builder therefore keeps this SSL_CTX
    // alive for the complete SNI callback and SSL_set_SSL_CTX
    // takes its own native reference.
    let target = unsafe { SslContextRef::from_ptr(pointer as *mut openssl_sys::SSL_CTX) };
    ssl.set_ssl_context(target)
        .map_err(|_| SniError::ALERT_FATAL)?;
    // SSL_set_SSL_CTX switches certificate settings but an
    // already-created SSL retains its verification store.
    // Node's per-SNI SecureContext also supplies the trust
    // store for a requested client certificate.
    let store = unsafe { openssl_sys::SSL_CTX_get_cert_store(target.as_ptr()) };
    if store.is_null() {
        return Ok(());
    }
    let retained = unsafe { X509_STORE_up_ref(store) };
    if retained != 1 || unsafe { openssl_sys::SSL_set0_verify_cert_store(ssl.as_ptr(), store) != 1 }
    {
        return Err(SniError::ALERT_FATAL);
    }
    Ok(())
}
