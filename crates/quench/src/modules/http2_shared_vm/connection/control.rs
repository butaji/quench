//! Connection control frames: SETTINGS, PING, GOAWAY, WINDOW_UPDATE, ALTSVC and ORIGIN.

use super::*;

impl Connection {
    pub(super) fn settings(&mut self, header: &frame::Header, payload: &[u8]) {
        if header.flags & flags::ACK != 0 {
            self.settings_ack(payload);
            return;
        }
        if !payload.len().is_multiple_of(frame::SETTING_LENGTH) {
            self.connection_error(ErrorCode::FrameSizeError);
            return;
        }
        let entries: Vec<(u16, u32)> = frame::settings_entries(payload).collect();
        for &(id, value) in &entries {
            if self.setting_is_invalid(id, value) {
                let code = if id == SettingId::InitialWindowSize as u16 {
                    ErrorCode::FlowControlError
                } else {
                    ErrorCode::ProtocolError
                };
                self.connection_error(code);
                return;
            }
        }
        self.apply_remote_settings(&entries);
    }

    /// The acknowledgement of our SETTINGS: it applies the values we sent.
    fn settings_ack(&mut self, payload: &[u8]) {
        if !payload.is_empty() {
            self.connection_error(ErrorCode::FrameSizeError);
            return;
        }
        let Some((entries, sent)) = self.sent_settings.pop_front() else {
            self.connection_error(ErrorCode::ProtocolError);
            return;
        };
        self.local.apply(&entries);
        self.decoder
            .set_limit(self.local.header_table_size as usize);
        self.events.push(Event::SettingsAck {
            duration: milliseconds_since(sent),
        });
    }

    /// Whether a SETTINGS entry carries a value the peer may not set.
    fn setting_is_invalid(&self, id: u16, value: u32) -> bool {
        match id {
            id if id == SettingId::EnablePush as u16 => {
                value > 1 || (self.role == Role::Client && value == 1)
            }
            id if id == SettingId::InitialWindowSize as u16 => i64::from(value) > frame::MAX_WINDOW,
            id if id == SettingId::MaxFrameSize as u16 => {
                !(frame::MIN_MAX_FRAME_SIZE..=frame::MAX_MAX_FRAME_SIZE).contains(&value)
            }
            id if id == SettingId::EnableConnectProtocol as u16 => value > 1,
            _ => false,
        }
    }

    /// The peer's SETTINGS: the first one replaces the assumed concurrency, a new window size
    /// moves every stream's send window, and the frame is acknowledged.
    fn apply_remote_settings(&mut self, entries: &[(u16, u32)]) {
        if !std::mem::replace(&mut self.remote_settings_received, true) {
            self.remote.max_concurrent_streams = Settings::INITIAL.max_concurrent_streams;
        }
        let previous_window = i64::from(self.remote.initial_window_size);
        self.remote.apply(entries);
        let delta = i64::from(self.remote.initial_window_size) - previous_window;
        for stream in self.streams.values_mut() {
            stream.send_window += delta;
        }
        self.encoder
            .set_peer_limit(self.remote.header_table_size as usize);
        frame::write(&mut self.output, Kind::Settings, flags::ACK, 0, &[]);
        self.events.push(Event::RemoteSettings);
    }

    pub(super) fn ping_frame(&mut self, header: &frame::Header, payload: &[u8]) {
        let Ok(payload) = <[u8; frame::PING_LENGTH]>::try_from(payload) else {
            self.connection_error(ErrorCode::FrameSizeError);
            return;
        };
        if header.flags & flags::ACK == 0 {
            frame::write(&mut self.output, Kind::Ping, flags::ACK, 0, &payload);
            self.events.push(Event::Ping { payload });
        } else if let Some(sent) = self.pings.pop_front() {
            self.events.push(Event::PingAck {
                payload,
                duration: milliseconds_since(sent),
            });
        }
    }

    pub(super) fn goaway_frame(&mut self, payload: &[u8]) {
        if payload.len() < frame::GOAWAY_FIXED_LENGTH {
            self.connection_error(ErrorCode::FrameSizeError);
            return;
        }
        let last_stream = frame::read_u32(payload) & MAX_STREAM_ID;
        let code = frame::read_u32(&payload[frame::GOAWAY_LAST_STREAM_LENGTH..]);
        self.events.push(Event::Goaway {
            code,
            last_stream,
            data: payload[frame::GOAWAY_FIXED_LENGTH..].to_vec(),
        });
        let refused: Vec<u32> = self
            .opened
            .iter()
            .copied()
            .filter(|&id| id > last_stream && initiator(id) == self.role)
            .collect();
        for id in refused {
            self.remove_stream(id);
            self.events.push(Event::StreamClosed {
                stream: id,
                code: ErrorCode::RefusedStream as u32,
                peer_reset: false,
            });
        }
    }

    pub(super) fn window_update_frame(&mut self, header: &frame::Header, payload: &[u8]) {
        if payload.len() != frame::WINDOW_UPDATE_LENGTH {
            self.connection_error(ErrorCode::FrameSizeError);
            return;
        }
        let increment = i64::from(frame::read_u32(payload) & MAX_STREAM_ID);
        if header.stream == 0 {
            if increment == 0 {
                self.connection_error(ErrorCode::ProtocolError);
                return;
            }
            self.send_window += increment;
            if self.send_window > frame::MAX_WINDOW {
                self.connection_error(ErrorCode::FlowControlError);
            }
            return;
        }
        let Some(stream) = self.streams.get_mut(&header.stream) else {
            return;
        };
        if increment == 0 {
            self.reset(header.stream, ErrorCode::ProtocolError as u32);
            return;
        }
        stream.send_window += increment;
        if stream.send_window > frame::MAX_WINDOW {
            self.reset(header.stream, ErrorCode::FlowControlError as u32);
        }
    }

    pub(super) fn altsvc_frame(&mut self, header: &frame::Header, payload: &[u8]) {
        if self.role == Role::Server || payload.len() < frame::ALTSVC_ORIGIN_LENGTH {
            return;
        }
        let origin_length = usize::from(frame::read_u16(payload));
        let Some(value) = payload.get(frame::ALTSVC_ORIGIN_LENGTH + origin_length..) else {
            return;
        };
        let origin = payload
            [frame::ALTSVC_ORIGIN_LENGTH..frame::ALTSVC_ORIGIN_LENGTH + origin_length]
            .to_vec();
        self.events.push(Event::AltSvc {
            stream: header.stream,
            origin,
            value: value.to_vec(),
        });
    }

    pub(super) fn origin_frame(&mut self, header: &frame::Header, payload: &[u8]) {
        if self.role == Role::Server || header.stream != 0 {
            return;
        }
        let mut origins = Vec::new();
        let mut rest = payload;
        while rest.len() >= frame::ORIGIN_ENTRY_LENGTH {
            let length = usize::from(frame::read_u16(rest));
            let Some(origin) =
                rest.get(frame::ORIGIN_ENTRY_LENGTH..frame::ORIGIN_ENTRY_LENGTH + length)
            else {
                return;
            };
            origins.push(origin.to_vec());
            rest = &rest[frame::ORIGIN_ENTRY_LENGTH + length..];
        }
        self.events.push(Event::Origin { origins });
    }
}
