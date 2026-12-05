//! The `http` intrinsics: the private symbols the classes key their state with, the classes
//! and shared listeners the members construct or delegate to, and their roots.

use crate::modules::js::{Context, Outcome, node_state};
use quench_runtime::{RootId, RootedError};

/// The private symbols the classes key their state with, by Node's names.
#[derive(Clone, Copy)]
pub(crate) enum Slot {
    OutHeaders,
    NeedDrain,
    Corked,
    HighWaterMark,
    UniqueHeaders,
    Errored,
    RejectNonStandardBodyWrites,
    BytesWritten,
    Socket,
    Headers,
    HeadersDistinct,
    HeadersCount,
    Trailers,
    TrailersDistinct,
    TrailersCount,
    /// A parser object's host parser id.
    ParserId,
    /// A server connection's bookkeeping (`state` in `connectionListenerInternal`).
    ConnectionState,
    RequestOptions,
    Error,
    IncomingMessageClass,
    ServerResponseClass,
    /// A server's connection-checking interval timer.
    ConnectionsCheckingInterval,
    /// A server's tracked connections, for timeouts and `closeIdleConnections`.
    Connections,
    /// A server response's `close` listener on its socket (`onServerResponseClose`).
    CloseListener,
    /// A socket's agent bookkeeping listeners (`installListeners`).
    AgentListeners,
    /// An agent's `keylog` forwarder for its sockets, once something listens (`kOnKeylog`).
    OnKeylog,
}

impl Slot {
    const ALL: [Slot; 26] = [
        Self::OutHeaders,
        Self::NeedDrain,
        Self::Corked,
        Self::HighWaterMark,
        Self::UniqueHeaders,
        Self::Errored,
        Self::RejectNonStandardBodyWrites,
        Self::BytesWritten,
        Self::Socket,
        Self::Headers,
        Self::HeadersDistinct,
        Self::HeadersCount,
        Self::Trailers,
        Self::TrailersDistinct,
        Self::TrailersCount,
        Self::ParserId,
        Self::ConnectionState,
        Self::RequestOptions,
        Self::Error,
        Self::IncomingMessageClass,
        Self::ServerResponseClass,
        Self::ConnectionsCheckingInterval,
        Self::Connections,
        Self::CloseListener,
        Self::AgentListeners,
        Self::OnKeylog,
    ];

    /// Node's name of each slot, in the declaration order `ALL` keeps.
    const NAMES: [&'static str; Slot::ALL.len()] = [
        "kOutHeaders",
        "kNeedDrain",
        "corked",
        "kHighWaterMark",
        "kUniqueHeaders",
        "errored",
        "kRejectNonStandardBodyWrites",
        "kBytesWritten",
        "kSocket",
        "kHeaders",
        "kHeadersDistinct",
        "kHeadersCount",
        "kTrailers",
        "kTrailersDistinct",
        "kTrailersCount",
        "kParserId",
        "kConnectionState",
        "kRequestOptions",
        "kError",
        "IncomingMessage",
        "ServerResponse",
        "http.server.connectionsCheckingInterval",
        "http.server.connections",
        "onServerResponseClose",
        "kAgentListeners",
        "onkeylog",
    ];

    fn description(self) -> &'static str {
        Self::NAMES[self as usize]
    }
}

/// The classes, objects and shared listeners the members construct, inspect or delegate to.
#[derive(Clone, Copy)]
pub(crate) enum Class {
    OutgoingMessage,
    IncomingMessage,
    ServerResponse,
    ClientRequest,
    Agent,
    Server,
    StatusCodes,
    GlobalAgent,
    Net,
    ClientSocketClose,
    ClientSocketError,
    ClientSocketEnd,
    ClientSocketData,
    ClientSocketDrain,
    ClientResponseTimeout,
    ClientRequestTimeout,
    ClientResponseEnd,
    ClientRequestFinish,
    FreeSocketError,
}

impl Class {
    const COUNT: usize = Class::FreeSocketError as usize + 1;
}

#[derive(Clone, Copy)]
pub(crate) struct Intrinsics {
    slots: [RootId; Slot::ALL.len()],
    classes: [RootId; Class::COUNT],
}

crate::host::startup_snapshot::host_snap_struct!(Intrinsics { slots, classes });

const _: () = {
    let mut index = 0;
    while index < Slot::ALL.len() {
        assert!(Slot::ALL[index] as usize == index);
        index += 1;
    }
};

/// Creates the symbols and the empty class roots of `http`, before its classes are built.
pub(super) fn install_intrinsics(c: &mut Context<'_>) -> Result<(), RootedError> {
    let undefined = c.undefined();
    let mut slots = [undefined; Slot::ALL.len()];
    for which in Slot::ALL {
        let symbol = c.symbol_rooted(Some(which.description()));
        slots[which as usize] = c.retain(symbol)?;
    }
    let mut classes = [undefined; Class::COUNT];
    for class in &mut classes {
        *class = c.retain(undefined)?;
    }
    node_state(c).borrow_mut().http.intrinsics = Some(Intrinsics { slots, classes });
    Ok(())
}

fn intrinsics(c: &mut Context<'_>) -> Result<Intrinsics, RootedError> {
    node_state(c)
        .borrow()
        .http
        .intrinsics
        .ok_or_else(|| RootedError::host("http module is not initialized"))
}

pub(crate) fn slot(c: &mut Context<'_>, slot: Slot) -> Outcome {
    Ok(intrinsics(c)?.slots[slot as usize])
}

pub(crate) fn class(c: &mut Context<'_>, class: Class) -> Outcome {
    Ok(intrinsics(c)?.classes[class as usize])
}

impl crate::modules::js::SlotKey for Slot {
    #[inline]
    fn key(self, c: &mut Context<'_>) -> Outcome {
        slot(c, self)
    }
}

/// Replace a class root, as `http.globalAgent = agent` replaces the default agent.
pub(crate) fn set_class(
    c: &mut Context<'_>,
    which: Class,
    value: RootId,
) -> Result<(), RootedError> {
    let retained = c.retain(value)?;
    let shared = node_state(c);
    let previous = {
        let mut state = shared.borrow_mut();
        let intrinsics = state
            .http
            .intrinsics
            .as_mut()
            .ok_or_else(|| RootedError::host("http module is not initialized"))?;
        std::mem::replace(&mut intrinsics.classes[which as usize], retained)
    };
    c.release_root(previous);
    Ok(())
}
