//! Frames a connection queues for the peer: the SETTINGS, PING, GOAWAY, WINDOW_UPDATE,
//! ALTSVC and ORIGIN frames it submits, and the bytes and events it hands out.

use super::*;

impl Connection {
    /// A connection whose client preface, if it is a client, is already queued; its first
    /// frame must be the SETTINGS frame `submit_settings` queues (RFC 9113 §3.4).
    pub(super) fn new(role: Role) -> Self {
        let mut connection = Self {
            role,
            local: Settings::INITIAL,
            sent_settings: VecDeque::new(),
            remote: Settings {
                max_concurrent_streams: ASSUMED_PEER_MAX_CONCURRENT_STREAMS,
                ..Settings::INITIAL
            },
            remote_settings_received: false,
            encoder: Encoder::new(),
            decoder: Decoder::new(),
            input: Vec::new(),
            awaiting_preface: role == Role::Server,
            output: Vec::new(),
            streams: FxHashMap::default(),
            opened: Vec::new(),
            next_stream_id: match role {
                Role::Client => CLIENT_FIRST_STREAM,
                Role::Server => SERVER_FIRST_STREAM,
            },
            last_peer_stream: 0,
            send_window: i64::from(frame::DEFAULT_WINDOW),
            recv_window: i64::from(frame::DEFAULT_WINDOW),
            recv_unacked: 0,
            block: None,
            pings: VecDeque::new(),
            goaway_sent: false,
            terminated: false,
            events: Vec::new(),
        };
        if role == Role::Client {
            connection.output.extend_from_slice(frame::PREFACE);
        }
        connection
    }

    /// The bytes to send: the frames queued so far, then the DATA the windows allow, in the
    /// order the streams opened. Framing DATA only here lets a reset submitted meanwhile
    /// discard what its stream still queued, as nghttp2 does.
    pub(super) fn take_output(&mut self) -> Vec<u8> {
        self.flush();
        std::mem::take(&mut self.output)
    }

    pub(super) fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    pub(super) fn has_events(&self) -> bool {
        !self.events.is_empty()
    }

    /// Whether frames or stream data still wait to be sent.
    pub(super) fn has_pending_data(&self) -> bool {
        !self.output.is_empty() || self.streams.values().any(|stream| !stream.queue.is_empty())
    }

    /// Whether `take_output` would yield bytes: queued frames, or DATA the windows allow.
    pub(super) fn wants_write(&self) -> bool {
        !self.terminated
            && (!self.output.is_empty()
                || self
                    .streams
                    .values()
                    .any(|stream| stream.sendable(self.send_window)))
    }

    pub(super) fn submit_settings(&mut self, entries: Vec<(u16, u32)>) -> Result<(), Refusal> {
        if self.sent_settings.len() >= MAX_OUTSTANDING {
            return Err(Refusal::TooManyPending);
        }
        frame::write(
            &mut self.output,
            Kind::Settings,
            0,
            0,
            &frame::settings_payload(&entries),
        );
        self.sent_settings.push_back((entries, Instant::now()));
        Ok(())
    }

    pub(super) fn ping(&mut self, payload: [u8; frame::PING_LENGTH]) -> Result<(), Refusal> {
        if self.pings.len() >= MAX_OUTSTANDING {
            return Err(Refusal::TooManyPending);
        }
        frame::write(&mut self.output, Kind::Ping, 0, 0, &payload);
        self.pings.push_back(Instant::now());
        Ok(())
    }

    /// A GOAWAY naming `last_stream`, or the last stream the peer opened when it is zero.
    pub(super) fn goaway(&mut self, code: u32, last_stream: u32, data: &[u8]) {
        if self.terminated {
            return;
        }
        let last = if last_stream == 0 {
            self.last_peer_stream
        } else {
            last_stream
        };
        let mut payload = Vec::with_capacity(frame::GOAWAY_FIXED_LENGTH + data.len());
        payload.extend_from_slice(&(last & MAX_STREAM_ID).to_be_bytes());
        payload.extend_from_slice(&code.to_be_bytes());
        payload.extend_from_slice(data);
        frame::write(&mut self.output, Kind::Goaway, 0, 0, &payload);
        self.goaway_sent = true;
    }

    /// End the connection with a final GOAWAY. Like nghttp2's terminating GOAWAY it is sent
    /// ahead of the frames still queued, which are then never sent.
    pub(super) fn terminate(&mut self, code: u32) {
        if self.terminated {
            return;
        }
        self.output.clear();
        self.goaway(code, 0, &[]);
        self.terminated = true;
    }

    pub(super) fn set_next_stream_id(&mut self, id: u32) {
        self.next_stream_id = id;
    }

    /// Grow or shrink the connection's receive window to `size` (`setLocalWindowSize`).
    pub(super) fn set_local_window_size(&mut self, size: i64) {
        let delta = size - self.recv_window;
        self.recv_window = size;
        if delta > 0 {
            self.window_update(0, delta);
        }
    }

    pub(super) fn window_update(&mut self, stream: u32, increment: i64) {
        frame::write(
            &mut self.output,
            Kind::WindowUpdate,
            0,
            stream,
            &(increment as u32).to_be_bytes(),
        );
    }

    pub(super) fn altsvc(&mut self, stream: u32, origin: &[u8], value: &[u8]) {
        let mut payload = (origin.len() as u16).to_be_bytes().to_vec();
        payload.extend_from_slice(origin);
        payload.extend_from_slice(value);
        frame::write(&mut self.output, Kind::AltSvc, 0, stream, &payload);
    }

    pub(super) fn origin(&mut self, origins: &[Vec<u8>]) {
        let mut payload = Vec::new();
        for origin in origins {
            payload.extend_from_slice(&(origin.len() as u16).to_be_bytes());
            payload.extend_from_slice(origin);
        }
        frame::write(&mut self.output, Kind::Origin, 0, 0, &payload);
    }

    pub(super) fn connection_error(&mut self, code: ErrorCode) {
        if self.terminated {
            return;
        }
        self.goaway(code as u32, 0, &[]);
        self.terminated = true;
        self.events
            .push(Event::ConnectionError { code: code as u32 });
    }
}
