//! One HTTP/2 connection's protocol state (RFC 9113): framing, header blocks, stream states,
//! flow control, settings, pings and GOAWAY. Bytes received go in with `receive`; submissions
//! queue frames; `take_output` yields the bytes to send and `take_events` what the session
//! must surface. Priority signals are read and ignored (RFC 9113 §5.3.2). The protocol's
//! parts live in the child modules.

use super::frame::{self, flags, ErrorCode, Kind, SettingId};
use super::hpack::{Decoder, Encoder, Field};
use crate::modules::half_close::HalfClose;
use crate::modules::net_socket_options::MILLISECONDS_PER_SECOND;
use rustc_hash::FxHashMap;
use std::collections::VecDeque;
use std::time::Instant;

#[path = "connection/blocks.rs"]
mod blocks;
#[path = "connection/control.rs"]
mod control;
#[path = "connection/flush.rs"]
mod flush;
#[path = "connection/inbound.rs"]
mod inbound;
#[path = "connection/output.rs"]
mod output;
#[path = "connection/state.rs"]
mod state;
#[path = "connection/streams.rs"]
mod streams;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Role {
    Client,
    Server,
}

/// The settings one endpoint is bound by (RFC 9113 §6.5.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Settings {
    pub(super) header_table_size: u32,
    pub(super) enable_push: bool,
    pub(super) max_concurrent_streams: u32,
    pub(super) initial_window_size: u32,
    pub(super) max_frame_size: u32,
    pub(super) max_header_list_size: u32,
    pub(super) enable_connect_protocol: bool,
}

impl Settings {
    /// The values in force before any SETTINGS frame; the unbounded limits read as the
    /// largest 32-bit value, as nghttp2 reports them.
    pub(super) const INITIAL: Settings = Settings {
        header_table_size: super::hpack::DEFAULT_TABLE_SIZE as u32,
        enable_push: true,
        max_concurrent_streams: u32::MAX,
        initial_window_size: frame::DEFAULT_WINDOW,
        max_frame_size: frame::MIN_MAX_FRAME_SIZE,
        max_header_list_size: u32::MAX,
        enable_connect_protocol: false,
    };

    fn set(&mut self, id: SettingId, value: u32) {
        match id {
            SettingId::HeaderTableSize => self.header_table_size = value,
            SettingId::EnablePush => self.enable_push = value != 0,
            SettingId::MaxConcurrentStreams => self.max_concurrent_streams = value,
            SettingId::InitialWindowSize => self.initial_window_size = value,
            SettingId::MaxFrameSize => self.max_frame_size = value,
            SettingId::MaxHeaderListSize => self.max_header_list_size = value,
            SettingId::EnableConnectProtocol => self.enable_connect_protocol = value != 0,
        }
    }

    /// Apply a SETTINGS payload's entries; unknown identifiers are ignored (RFC 9113 §6.5.2).
    fn apply(&mut self, entries: &[(u16, u32)]) {
        for &(id, value) in entries {
            if let Some(id) = SettingId::from_wire(id) {
                self.set(id, value);
            }
        }
    }
}

/// How a header block relates to its stream (nghttp2's `nghttp2_headers_category`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Category {
    Request = 0,
    Response = 1,
    PushResponse = 2,
    Headers = 3,
}

/// What the connection surfaces to its session, in the order it happened.
#[derive(Debug)]
pub(super) enum Event {
    Headers {
        stream: u32,
        category: Category,
        flags: u8,
        fields: Vec<Field>,
    },
    Data {
        stream: u32,
        bytes: Vec<u8>,
        end: bool,
    },
    /// A stream closed; `peer_reset` when by the peer's RST_STREAM.
    StreamClosed {
        stream: u32,
        code: u32,
        peer_reset: bool,
    },
    /// A chunk passed to `write` was framed.
    WriteDone {
        stream: u32,
    },
    /// A stream that awaits trailers drained its data.
    WantTrailers {
        stream: u32,
    },
    RemoteSettings,
    SettingsAck {
        duration: f64,
    },
    Ping {
        payload: [u8; frame::PING_LENGTH],
    },
    PingAck {
        payload: [u8; frame::PING_LENGTH],
        duration: f64,
    },
    Goaway {
        code: u32,
        last_stream: u32,
        data: Vec<u8>,
    },
    AltSvc {
        stream: u32,
        origin: Vec<u8>,
        value: Vec<u8>,
    },
    Origin {
        origins: Vec<Vec<u8>>,
    },
    /// The peer violated the protocol; a GOAWAY with `code` was sent and the connection
    /// accepts nothing more.
    ConnectionError {
        code: u32,
    },
}

/// A submission the connection cannot take.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Refusal {
    /// Every stream identifier is used (NGHTTP2_ERR_STREAM_ID_NOT_AVAILABLE).
    OutOfStreams,
    /// The stream is closed or unknown (NGHTTP2_ERR_STREAM_CLOSED).
    StreamClosed,
    /// Too many SETTINGS or PING frames await acknowledgement.
    TooManyPending,
}

/// The concurrency nghttp2 assumes of a peer until its first SETTINGS arrives.
const ASSUMED_PEER_MAX_CONCURRENT_STREAMS: u32 = 100;
/// Node's default `maxOutstandingPings` and `maxOutstandingSettings`.
const MAX_OUTSTANDING: usize = 10;
/// Peer-initiated stream identifiers: odd from clients, even from servers.
const CLIENT_FIRST_STREAM: u32 = 1;
const SERVER_FIRST_STREAM: u32 = 2;
const STREAM_ID_STEP: u32 = 2;
/// The largest stream identifier (31 bits).
const MAX_STREAM_ID: u32 = !frame::RESERVED_BIT;
/// A window is replenished once half of it was consumed, as nghttp2 does.
const WINDOW_UPDATE_DIVISOR: i64 = 2;

/// nghttp2's stream states, as `Http2Stream.state.state` reports them.
#[derive(Clone, Copy)]
pub(super) enum StreamPhase {
    Idle = 1,
    Open = 2,
    ReservedLocal = 3,
    ReservedRemote = 4,
    HalfClosedLocal = 5,
    HalfClosedRemote = 6,
    Closed = 7,
}

#[derive(Default)]
struct Stream {
    send_window: i64,
    recv_unacked: i64,
    close: HalfClose,
    /// Data awaiting the window, and how much of the first chunk was already framed.
    queue: VecDeque<Vec<u8>>,
    sent_of_first: usize,
    end_requested: bool,
    want_trailers: bool,
    trailers_asked: bool,
    /// The peer's final (non-informational) head arrived.
    final_head: bool,
    /// Promised by the peer (a client's pushed stream) and not yet answered.
    promised: bool,
    reserved_local: bool,
    /// A request or final response head was sent, so DATA may follow (RFC 9113 §8.1).
    head_sent: bool,
}

impl Stream {
    /// Whether flushing would frame something for this stream: data the windows allow, or
    /// the end of a drained stream.
    fn sendable(&self, connection_window: i64) -> bool {
        if self.close.is_local_closed() || !self.head_sent {
            return false;
        }
        if self.queue.is_empty() {
            self.end_requested && !(self.want_trailers && self.trailers_asked)
        } else {
            self.send_window > 0 && connection_window > 0
        }
    }
}

/// A header block being read across HEADERS or PUSH_PROMISE and CONTINUATION frames.
struct Block {
    stream: u32,
    promised: Option<u32>,
    flags: u8,
    fragment: Vec<u8>,
}

/// How far the connection has shut down. A GOAWAY was sent, or the connection terminated and
/// neither sends nor receives anything more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shutdown {
    Open,
    GoawaySent,
    Terminated,
}

impl Shutdown {
    fn goaway_sent(self) -> bool {
        !matches!(self, Self::Open)
    }

    fn terminated(self) -> bool {
        matches!(self, Self::Terminated)
    }

    fn send_goaway(&mut self) {
        if matches!(self, Self::Open) {
            *self = Self::GoawaySent;
        }
    }

    fn terminate(&mut self) {
        *self = Self::Terminated;
    }
}

/// Whether the client connection preface is still due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Preface {
    Awaiting,
    Received,
}

impl Preface {
    fn awaiting(self) -> bool {
        matches!(self, Self::Awaiting)
    }
}

/// Whether the peer's first SETTINGS frame arrived, replacing the values assumed of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PeerSettings {
    Assumed,
    Received,
}

impl PeerSettings {
    /// Records a SETTINGS frame. True for the first one.
    fn record(&mut self) -> bool {
        let first = *self == Self::Assumed;
        *self = Self::Received;
        first
    }
}

pub(super) struct Connection {
    role: Role,
    pub(super) local: Settings,
    sent_settings: VecDeque<(Vec<(u16, u32)>, Instant)>,
    pub(super) remote: Settings,
    remote_settings: PeerSettings,
    encoder: Encoder,
    decoder: Decoder,
    input: Vec<u8>,
    preface: Preface,
    output: Vec<u8>,
    streams: FxHashMap<u32, Stream>,
    /// The open streams' ids in the order they opened, the order their DATA is framed in.
    opened: Vec<u32>,
    next_stream_id: u32,
    last_peer_stream: u32,
    send_window: i64,
    recv_window: i64,
    recv_unacked: i64,
    block: Option<Block>,
    pings: VecDeque<Instant>,
    shutdown: Shutdown,
    events: Vec<Event>,
}

/// The numbers `Http2Session.state` reports.
pub(super) struct SessionState {
    pub(super) effective_local_window_size: f64,
    pub(super) effective_recv_data_length: f64,
    pub(super) next_stream_id: f64,
    pub(super) local_window_size: f64,
    pub(super) last_proc_stream_id: f64,
    pub(super) remote_window_size: f64,
    pub(super) outbound_queue_size: f64,
    pub(super) deflate_dynamic_table_size: f64,
    pub(super) inflate_dynamic_table_size: f64,
}

/// The numbers `Http2Stream.state` reports.
pub(super) struct StreamState {
    pub(super) phase: StreamPhase,
    pub(super) local_close: bool,
    pub(super) remote_close: bool,
    pub(super) local_window_size: f64,
}

/// The bytes a padded frame carries after its pad length and before its padding.
fn unpadded(header: &frame::Header, payload: &[u8]) -> Option<(usize, usize)> {
    if header.flags & flags::PADDED == 0 {
        return Some((0, payload.len()));
    }
    let padding = usize::from(*payload.first()?);
    let end = payload.len().checked_sub(padding)?;
    (end >= 1).then_some((1, end))
}

fn milliseconds_since(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * MILLISECONDS_PER_SECOND
}

/// The endpoint that opens stream `id`: clients odd ids, servers even (RFC 9113 §5.1.1).
fn initiator(id: u32) -> Role {
    if id % STREAM_ID_STEP == SERVER_FIRST_STREAM % STREAM_ID_STEP {
        Role::Server
    } else {
        Role::Client
    }
}

/// Whether stream `id` was opened by a server: a pushed stream.
pub(super) fn server_initiated(id: u32) -> bool {
    initiator(id) == Role::Server
}

/// Whether a head's `:status` is informational (1xx), as a response that is not final.
fn is_informational(fields: &[Field]) -> bool {
    const INFORMATIONAL: u8 = b'1';
    use crate::modules::http_shared_vm::parser::STATUS_DIGITS;
    fields
        .iter()
        .find(|field| field.name == b":status")
        .is_some_and(|field| field.value.len() == STATUS_DIGITS && field.value[0] == INFORMATIONAL)
}

#[cfg(test)]
#[path = "connection/tests.rs"]
mod tests;
