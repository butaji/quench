//! The private symbols and class roots the module keeps for its JavaScript objects.

use super::*;

/// The private symbols the classes key their state with, by Node's names.
#[derive(Clone, Copy)]
pub(super) enum Slot {
    /// The host handle id of a live session or stream (`kHandle`).
    Handle,
    Type,
    /// A session's or stream's `kState.flags`.
    Flags,
    DestroyCode,
    GoawayCode,
    GoawayLastStreamId,
    PendingAck,
    Encrypted,
    AlpnProtocol,
    Socket,
    Server,
    Authority,
    Protocol,
    Timeout,
    LocalSettings,
    RemoteSettings,
    PendingRequestCalls,
    Options,
    /// On a socket: the session bound to it (`kBoundSession`).
    BoundSession,
    Session,
    Id,
    RstCode,
    DidRead,
    TrailersReady,
    EndAfterHeaders,
    ShutdownWritableCalled,
    SentHeaders,
    RawHeaders,
    SentTrailers,
    InfoHeaders,
    Origin,
    Request,
    Response,
    OwnsFd,
    /// The compatibility objects' fields.
    CompatState,
    Stream,
    Headers,
    Trailers,
    RawTrailers,
    Aborted,
    /// The `Proxy` a session's or stream's `socket` is (`kProxySocket`).
    ProxySocket,
    /// A session's `kStrictSingleValueFields`.
    StrictSingleValueFields,
    /// A server's live sessions (`kSessions`).
    Sessions,
}

impl Slot {
    pub(super) const ALL: [Slot; 43] = [
        Self::Handle,
        Self::Type,
        Self::Flags,
        Self::DestroyCode,
        Self::GoawayCode,
        Self::GoawayLastStreamId,
        Self::PendingAck,
        Self::Encrypted,
        Self::AlpnProtocol,
        Self::Socket,
        Self::Server,
        Self::Authority,
        Self::Protocol,
        Self::Timeout,
        Self::LocalSettings,
        Self::RemoteSettings,
        Self::PendingRequestCalls,
        Self::Options,
        Self::BoundSession,
        Self::Session,
        Self::Id,
        Self::RstCode,
        Self::DidRead,
        Self::TrailersReady,
        Self::EndAfterHeaders,
        Self::ShutdownWritableCalled,
        Self::SentHeaders,
        Self::RawHeaders,
        Self::SentTrailers,
        Self::InfoHeaders,
        Self::Origin,
        Self::Request,
        Self::Response,
        Self::OwnsFd,
        Self::CompatState,
        Self::Stream,
        Self::Headers,
        Self::Trailers,
        Self::RawTrailers,
        Self::Aborted,
        Self::ProxySocket,
        Self::StrictSingleValueFields,
        Self::Sessions,
    ];
}

const _: () = {
    let mut index = 0;
    while index < Slot::ALL.len() {
        assert!(Slot::ALL[index] as usize == index);
        index += 1;
    }
};

/// The classes and shared functions the members construct or install.
#[derive(Clone, Copy)]
pub(super) enum Class {
    Http2Session,
    ServerHttp2Session,
    ClientHttp2Session,
    Http2Stream,
    ServerHttp2Stream,
    ClientHttp2Stream,
    Http2Server,
    Http2SecureServer,
    Http2ServerRequest,
    Http2ServerResponse,
    /// `kSensitiveHeaders`, exported as `sensitiveHeaders`.
    SensitiveHeaders,
    /// `emit(self, ...args)`, as `process.nextTick` defers an event.
    Emit,
    /// `setupCompat`, a server's `newListener` listener until `request` is listened for.
    SetupCompat,
    /// The session's socket listeners and the stream's `kMaybeDestroy` listener.
    SocketError,
    SocketClose,
    StreamMaybeDestroy,
    /// The `Proxy` handlers of a session's socket and of a compatibility object's socket.
    SessionSocketHandler,
    StreamSocketHandler,
}

impl Class {
    pub(super) const COUNT: usize = Class::StreamSocketHandler as usize + 1;
}

#[derive(Clone, Copy)]
pub(crate) struct Intrinsics {
    pub(super) slots: [RootId; Slot::ALL.len()],
    pub(super) classes: [RootId; Class::COUNT],
}

crate::host::startup_snapshot::host_snap_struct!(Intrinsics { slots, classes });
