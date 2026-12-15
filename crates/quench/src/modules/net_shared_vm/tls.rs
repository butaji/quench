//! Encrypted sessions of shared TCP sockets: encrypt, authorize and TLS state.
use super::*;
use crate::host::shared_vm::operation;

pub(crate) enum EncryptError {
    OpenSsl(openssl::error::ErrorStack),
    NotConnected,
    AlreadyEncrypted,
}
fn encrypt_endpoint(
    endpoint: Endpoint,
    ssl: openssl::ssl::Ssl,
    role: encrypted::Role,
    start: encrypted::Start,
) -> (Option<Endpoint>, Result<(), (bool, EncryptError)>) {
    let Endpoint::Socket(mut socket) = endpoint else {
        return (Some(endpoint), Err((false, EncryptError::NotConnected)));
    };
    let raw = match socket.stream {
        SocketStream::Plain(raw) => raw,
        encrypted @ SocketStream::Encrypted(_) => {
            socket.stream = encrypted;
            return (
                Some(Endpoint::Socket(socket)),
                Err((false, EncryptError::AlreadyEncrypted)),
            );
        }
    };
    let referenced = socket.referenced.has_ref();
    match encrypted::EncryptedStream::new(ssl, raw, role, start) {
        Ok(tls) => {
            // Its transport errors reach the TLS socket (`transport_poll`).
            let _ = operation!("tlsSocketTransportError");
            socket.stream = SocketStream::Encrypted(Box::new(tls));
            (Some(Endpoint::Socket(socket)), Ok(()))
        }
        Err(error) => (None, Err((referenced, EncryptError::OpenSsl(error)))),
    }
}

pub(crate) fn encrypt(
    transport: &mut Transport,
    id: u64,
    ssl: openssl::ssl::Ssl,
    role: encrypted::Role,
    start: encrypted::Start,
) -> Result<(), EncryptError> {
    let outcome = transport
        .endpoints
        .transition(id, |endpoint| encrypt_endpoint(endpoint, ssl, role, start));
    match outcome {
        None => Err(EncryptError::NotConnected),
        Some(Ok(())) => Ok(()),
        Some(Err((referenced, error @ EncryptError::OpenSsl(_)))) => {
            request_socket_close(transport, id, referenced);
            Err(error)
        }
        Some(Err((_, error))) => Err(error),
    }
}
pub(crate) fn authorize(transport: &mut Transport, id: u64) {
    if let Some(SharedSocket {
        stream: SocketStream::Encrypted(tls),
        ..
    }) = transport.socket_mut(id)
    {
        tls.authorize();
    }
}
pub(crate) fn start_tls(transport: &mut Transport, id: u64) {
    if let Some(SharedSocket {
        stream: SocketStream::Encrypted(tls),
        ..
    }) = transport.socket_mut(id)
    {
        tls.start();
    }
}
pub(crate) fn tls_is_dormant(transport: &Transport, id: u64) -> bool {
    transport.socket(id).is_some_and(
        |socket| matches!(&socket.stream, SocketStream::Encrypted(tls) if tls.dormant()),
    )
}
pub(crate) fn receive_tls(transport: &mut Transport, id: u64, bytes: &[u8]) {
    if let Some(SharedSocket {
        stream: SocketStream::Encrypted(tls),
        ..
    }) = transport.socket_mut(id)
    {
        tls.receive(bytes);
    }
}
pub(crate) fn tls_info(transport: &Transport, id: u64) -> Option<&openssl::ssl::SslRef> {
    match &transport.socket(id)?.stream {
        SocketStream::Encrypted(tls) => Some(tls.ssl()),
        SocketStream::Plain(..) => None,
    }
}
