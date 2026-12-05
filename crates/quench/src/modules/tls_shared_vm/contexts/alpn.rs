//! ALPN protocol selection: the server's first advertised protocol the client also offers.

pub(super) fn select_alpn_protocol<'a>(
    server: &[u8],
    client: &'a [u8],
) -> Result<&'a [u8], openssl::ssl::AlpnError> {
    if server.is_empty() {
        return Err(openssl::ssl::AlpnError::NOACK);
    }

    let mut server_offset = 0;
    while server_offset < server.len() {
        let server_len = usize::from(server[server_offset]);
        let server_end = server_offset + 1 + server_len;
        if server_end > server.len() {
            return Err(openssl::ssl::AlpnError::ALERT_FATAL);
        }
        let server_protocol = &server[server_offset + 1..server_end];
        if let Some(protocol) = matching_client_protocol(server_protocol, client)? {
            return Ok(protocol);
        }
        server_offset = server_end;
    }

    // ALPN is optional only when the peer sent no ALPN extension. If it did
    // offer protocols but none are supported, reject the handshake with the
    // no-application-protocol alert; otherwise incompatible clients remain
    // connected and can hang waiting for an error that TLS never sends.
    if client.is_empty() {
        Err(openssl::ssl::AlpnError::NOACK)
    } else {
        Err(openssl::ssl::AlpnError::ALERT_FATAL)
    }
}

/// The client's offered protocol equal to `server_protocol`, if the client offers it.
fn matching_client_protocol<'a>(
    server_protocol: &[u8],
    client: &'a [u8],
) -> Result<Option<&'a [u8]>, openssl::ssl::AlpnError> {
    let mut client_offset = 0;
    while client_offset < client.len() {
        let client_len = usize::from(client[client_offset]);
        let client_end = client_offset + 1 + client_len;
        if client_end > client.len() {
            return Err(openssl::ssl::AlpnError::ALERT_FATAL);
        }
        if server_protocol == &client[client_offset + 1..client_end] {
            return Ok(Some(&client[client_offset + 1..client_end]));
        }
        client_offset = client_end;
    }
    Ok(None)
}
