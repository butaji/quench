//! Header blocks: HEADERS, PUSH_PROMISE and their CONTINUATION frames, read whole and then
//! surfaced as one event.

use super::*;

impl Connection {
    pub(super) fn headers(&mut self, header: &frame::Header, payload: &[u8]) {
        let Some((mut start, end)) = unpadded(header, payload) else {
            self.connection_error(ErrorCode::ProtocolError);
            return;
        };
        if header.flags & flags::PRIORITY != 0 {
            start += frame::PRIORITY_LENGTH;
            if start > end {
                self.connection_error(ErrorCode::FrameSizeError);
                return;
            }
        }
        self.begin_block(header, None, &payload[start..end]);
    }

    pub(super) fn push_promise(&mut self, header: &frame::Header, payload: &[u8]) {
        if self.role == Role::Server || !self.local.enable_push {
            self.connection_error(ErrorCode::ProtocolError);
            return;
        }
        let Some((start, end)) = unpadded(header, payload)
            .filter(|(start, end)| end - start >= frame::PUSH_PROMISE_ID_LENGTH)
        else {
            self.connection_error(ErrorCode::ProtocolError);
            return;
        };
        let promised = frame::read_u32(&payload[start..]) & MAX_STREAM_ID;
        self.begin_block(
            header,
            Some(promised),
            &payload[start + frame::PUSH_PROMISE_ID_LENGTH..end],
        );
    }

    fn begin_block(&mut self, header: &frame::Header, promised: Option<u32>, fragment: &[u8]) {
        let block = Block {
            stream: header.stream,
            promised,
            flags: header.flags,
            fragment: fragment.to_vec(),
        };
        if header.flags & flags::END_HEADERS != 0 {
            self.complete_block(block);
        } else {
            self.block = Some(block);
        }
    }

    pub(super) fn continuation(&mut self, header: &frame::Header, payload: &[u8]) {
        let Some(mut block) = self.block.take() else {
            self.connection_error(ErrorCode::ProtocolError);
            return;
        };
        block.fragment.extend_from_slice(payload);
        if header.flags & flags::END_HEADERS != 0 {
            self.complete_block(block);
        } else {
            self.block = Some(block);
        }
    }

    /// A header block once complete: its fields surface as one event, or the block is refused.
    fn complete_block(&mut self, block: Block) {
        let Ok(fields) = self.decoder.decode(&block.fragment) else {
            self.connection_error(ErrorCode::CompressionError);
            return;
        };
        let event_flags =
            (block.flags & (flags::END_STREAM | flags::PRIORITY)) | flags::END_HEADERS;
        if let Some(promised) = block.promised {
            self.complete_promised(block.stream, promised, fields);
            return;
        }
        let id = block.stream;
        let end_stream = block.flags & flags::END_STREAM != 0;
        let Some(category) = self.block_category(id, end_stream, &fields) else {
            return;
        };
        if end_stream {
            if let Some(stream) = self.streams.get_mut(&id) {
                stream.state = stream.state.close_remote();
            }
        }
        self.events.push(Event::Headers {
            stream: id,
            category,
            flags: event_flags,
            fields,
        });
        if end_stream {
            self.close_if_done(id);
        }
    }

    /// A stream the server promised on `stream` (a push): reserved, then surfaced as a request.
    fn complete_promised(&mut self, stream: u32, promised: u32, fields: Vec<Field>) {
        if !self.streams.contains_key(&stream)
            || !server_initiated(promised)
            || !self.idle(promised)
        {
            self.connection_error(ErrorCode::ProtocolError);
            return;
        }
        self.last_peer_stream = promised;
        let pushed = self.open_stream(StreamPhase::ReservedRemote);
        self.insert_stream(promised, pushed);
        self.events.push(Event::Headers {
            stream: promised,
            category: Category::Request,
            flags: flags::END_HEADERS,
            fields,
        });
    }

    /// The category of a head on stream `id`, or `None` when the head ends with no event.
    fn block_category(&mut self, id: u32, end_stream: bool, fields: &[Field]) -> Option<Category> {
        match self.streams.get_mut(&id) {
            Some(stream) if stream.state.is_remote_closed() => {
                self.reset(id, ErrorCode::StreamClosed as u32);
                None
            }
            Some(stream) if self.role == Role::Client && stream.response == Response::Awaited => {
                let informational = !end_stream && is_informational(fields);
                stream.response.receive(informational);
                let pushed = stream.state == StreamPhase::ReservedRemote;
                stream.state = stream.state.receive_head();
                Some(if pushed {
                    Category::PushResponse
                } else {
                    Category::Response
                })
            }
            Some(_) => Some(Category::Headers),
            None => self.open_peer_stream(id),
        }
    }

    /// A head that opens a stream the peer chose; once a GOAWAY was sent it is refused.
    fn open_peer_stream(&mut self, id: u32) -> Option<Category> {
        if self.role == Role::Client || !self.idle(id) {
            self.connection_error(ErrorCode::ProtocolError);
            return None;
        }
        self.last_peer_stream = id;
        if self.shutdown.goaway_sent() {
            frame::write(
                &mut self.output,
                Kind::RstStream,
                0,
                id,
                &(ErrorCode::RefusedStream as u32).to_be_bytes(),
            );
            return None;
        }
        let stream = self.open_stream(StreamPhase::Open);
        self.insert_stream(id, stream);
        Some(Category::Request)
    }
}
