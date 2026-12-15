//! Inbound frames: each frame's shape is checked, then it is routed to the stream, header-block
//! or control handler that owns its kind.

use super::*;

impl Connection {
    /// Read `bytes` from the peer.
    pub(in crate::modules::http2_shared_vm) fn receive(&mut self, bytes: &[u8]) {
        if self.shutdown.terminated() {
            return;
        }
        self.input.extend_from_slice(bytes);
        let input = std::mem::take(&mut self.input);
        let mut at = 0;
        if self.preface.awaiting() {
            let seen = input.len().min(frame::PREFACE.len());
            if input[..seen] != frame::PREFACE[..seen] {
                self.connection_error(ErrorCode::ProtocolError);
                return;
            }
            if seen < frame::PREFACE.len() {
                self.input = input;
                return;
            }
            self.preface = Preface::Received;
            at = frame::PREFACE.len();
        }
        while input.len() - at >= frame::HEADER_LENGTH && !self.shutdown.terminated() {
            let header = frame::Header::read(&input[at..]);
            if header.length > self.local.max_frame_size as usize {
                self.connection_error(ErrorCode::FrameSizeError);
                break;
            }
            let end = at + frame::HEADER_LENGTH + header.length;
            if end > input.len() {
                break;
            }
            self.frame(&header, &input[at + frame::HEADER_LENGTH..end]);
            at = end;
        }
        if !self.shutdown.terminated() {
            self.input = input[at..].to_vec();
        }
    }

    /// Whether `id` names a stream the peer may still open or that we opened and closed.
    pub(in crate::modules::http2_shared_vm) fn idle(&self, id: u32) -> bool {
        if initiator(id) != self.role {
            id > self.last_peer_stream
        } else {
            id >= self.next_stream_id
        }
    }

    fn frame(&mut self, header: &frame::Header, payload: &[u8]) {
        let kind = Kind::from_wire(header.kind);
        if let Some(block) = &self.block {
            if kind != Some(Kind::Continuation) || header.stream != block.stream {
                self.connection_error(ErrorCode::ProtocolError);
                return;
            }
        }
        if !stream_id_fits(kind, header.stream) {
            self.connection_error(ErrorCode::ProtocolError);
            return;
        }
        if let Some(kind) = kind {
            self.dispatch(kind, header, payload);
        }
    }

    fn dispatch(&mut self, kind: Kind, header: &frame::Header, payload: &[u8]) {
        match kind {
            Kind::Data => self.data(header, payload),
            Kind::Headers => self.headers(header, payload),
            Kind::Priority => self.priority_frame(payload),
            Kind::RstStream => self.rst_stream_frame(header, payload),
            Kind::PushPromise => self.push_promise(header, payload),
            Kind::Continuation => self.continuation(header, payload),
            Kind::Settings
            | Kind::Ping
            | Kind::Goaway
            | Kind::WindowUpdate
            | Kind::AltSvc
            | Kind::Origin => self.control_frame(kind, header, payload),
        }
    }

    /// The connection-level frames `dispatch` does not route to a stream.
    fn control_frame(&mut self, kind: Kind, header: &frame::Header, payload: &[u8]) {
        match kind {
            Kind::Settings => self.settings(header, payload),
            Kind::Ping => self.ping_frame(header, payload),
            Kind::Goaway => self.goaway_frame(payload),
            Kind::WindowUpdate => self.window_update_frame(header, payload),
            Kind::AltSvc => self.altsvc_frame(header, payload),
            Kind::Origin => self.origin_frame(header, payload),
            Kind::Data
            | Kind::Headers
            | Kind::Priority
            | Kind::RstStream
            | Kind::PushPromise
            | Kind::Continuation => {}
        }
    }

    /// PRIORITY signals are read and ignored; only their length is checked.
    fn priority_frame(&mut self, payload: &[u8]) {
        if payload.len() != frame::PRIORITY_LENGTH {
            self.connection_error(ErrorCode::FrameSizeError);
        }
    }

    fn rst_stream_frame(&mut self, header: &frame::Header, payload: &[u8]) {
        if payload.len() != frame::RST_STREAM_LENGTH {
            self.connection_error(ErrorCode::FrameSizeError);
            return;
        }
        if self.remove_stream(header.stream).is_some() {
            self.events.push(Event::StreamClosed {
                stream: header.stream,
                code: frame::read_u32(payload),
                peer_reset: true,
            });
        }
    }

    fn data(&mut self, header: &frame::Header, payload: &[u8]) {
        let Some((start, end)) = unpadded(header, payload) else {
            self.connection_error(ErrorCode::ProtocolError);
            return;
        };
        let length = payload.len() as i64;
        self.recv_connection_bytes(length);
        let id = header.stream;
        let threshold = i64::from(self.local.initial_window_size) / WINDOW_UPDATE_DIVISOR;
        let Some(stream) = self.streams.get_mut(&id) else {
            self.data_on_closed_stream(id);
            return;
        };
        if stream.state.is_remote_closed() {
            self.reset(id, ErrorCode::StreamClosed as u32);
            return;
        }
        let end_stream = header.flags & flags::END_STREAM != 0;
        stream.recv_unacked += length;
        let replenish = (!end_stream && stream.recv_unacked >= threshold)
            .then(|| std::mem::take(&mut stream.recv_unacked));
        if end_stream {
            stream.state = stream.state.close_remote();
        }
        if let Some(increment) = replenish.filter(|&increment| increment > 0) {
            self.window_update(id, increment);
        }
        self.events.push(Event::Data {
            stream: id,
            bytes: payload[start..end].to_vec(),
            end: end_stream,
        });
        if end_stream {
            self.close_if_done(id);
        }
    }

    /// Counts DATA bytes against the connection's receive window, replenishing it at half.
    fn recv_connection_bytes(&mut self, length: i64) {
        self.recv_unacked += length;
        if self.recv_unacked >= self.recv_window / WINDOW_UPDATE_DIVISOR {
            let increment = std::mem::take(&mut self.recv_unacked);
            self.window_update(0, increment);
        }
    }

    /// DATA for a stream that is not open: a protocol error on an idle identifier, else
    /// refused with RST_STREAM.
    fn data_on_closed_stream(&mut self, id: u32) {
        if self.idle(id) {
            self.connection_error(ErrorCode::ProtocolError);
        } else {
            frame::write(
                &mut self.output,
                Kind::RstStream,
                0,
                id,
                &(ErrorCode::StreamClosed as u32).to_be_bytes(),
            );
        }
    }
}

/// Whether a frame's stream identifier suits its kind: connection frames name stream 0 and
/// stream frames never do.
fn stream_id_fits(kind: Option<Kind>, stream: u32) -> bool {
    let connection_frame = matches!(kind, Some(Kind::Settings | Kind::Ping | Kind::Goaway));
    let stream_frame = matches!(
        kind,
        Some(
            Kind::Data
                | Kind::Headers
                | Kind::Priority
                | Kind::RstStream
                | Kind::PushPromise
                | Kind::Continuation
        )
    );
    !((connection_frame && stream != 0) || (stream_frame && stream == 0))
}
