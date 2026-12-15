//! Encrypted sessions of shared TCP sockets: encrypt, authorize and TLS state.
use super::*;
use crate::host::shared_vm::operation;

pub(crate) enum EncryptError {
    OpenSsl(openssl::error::ErrorStack),
    NotConnected,
    AlreadyEncrypted,
}
pub(crate) fn encrypt(
    transport: &mut Transport,
    id: u64,
    ssl: openssl::ssl::Ssl,
    role: encrypted::Role,
    start: encrypted::Start,
) -> Result<(), EncryptError> {
    let Some(mut socket) = transport.sockets.remove(&id) else {
        return Err(EncryptError::NotConnected);
    };
    let raw = match socket.stream {
        SocketStream::Plain(raw) => raw,
        encrypted @ SocketStream::Encrypted(_) => {
            socket.stream = encrypted;
            transport.sockets.insert(id, socket);
            return Err(EncryptError::AlreadyEncrypted);
        }
    };
    let referenced = socket.referenced.has_ref();
    match encrypted::EncryptedStream::new(ssl, raw, role, start) {
        Ok(tls) => {
            // Its transport errors reach the TLS socket (`transport_poll`).
            let _ = operation!("tlsSocketTransportError");
            socket.stream = SocketStream::Encrypted(Box::new(tls));
            transport.sockets.insert(id, socket);
            Ok(())
        }
        Err(error) => {
            request_socket_close(transport, id, referenced);
            Err(EncryptError::OpenSsl(error))
        }
    }
}
pub(crate) fn authorize(transport: &mut Transport, id: u64) {
    if let Some(SharedSocket {
        stream: SocketStream::Encrypted(tls),
        ..
    }) = transport.sockets.get_mut(&id)
    {
        tls.authorize();
    }
}
pub(crate) fn start_tls(transport: &mut Transport, id: u64) {
    if let Some(SharedSocket {
        stream: SocketStream::Encrypted(tls),
        ..
    }) = transport.sockets.get_mut(&id)
    {
        tls.start();
    }
}
pub(crate) fn tls_is_dormant(transport: &Transport, id: u64) -> bool {
    transport.sockets.get(&id).is_some_and(
        |socket| matches!(&socket.stream, SocketStream::Encrypted(tls) if tls.dormant()),
    )
}
pub(crate) fn receive_tls(transport: &mut Transport, id: u64, bytes: &[u8]) {
    if let Some(SharedSocket {
        stream: SocketStream::Encrypted(tls),
        ..
    }) = transport.sockets.get_mut(&id)
    {
        tls.receive(bytes);
    }
}
pub(crate) fn tls_info(transport: &Transport, id: u64) -> Option<&openssl::ssl::SslRef> {
    match &transport.sockets.get(&id)?.stream {
        SocketStream::Encrypted(tls) => Some(tls.ssl()),
        SocketStream::Plain(..) => None,
    }
}
