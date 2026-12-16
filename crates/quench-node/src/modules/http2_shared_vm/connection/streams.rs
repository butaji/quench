//! Stream lifecycle: opening streams for requests, responses and pushes, the data and
//! trailers submitted on them, and their closing.

use super::*;

impl Connection {
    pub(super) fn insert_stream(&mut self, id: u32, stream: Stream) {
        self.streams.insert(id, stream);
        self.opened.push(id);
    }

    pub(super) fn remove_stream(&mut self, id: u32) -> Option<Stream> {
        let stream = self.streams.remove(&id)?;
        self.opened.retain(|opened| *opened != id);
        Some(stream)
    }

    pub(super) fn open_stream(&self, state: StreamPhase) -> Stream {
        Stream {
            state,
            send_window: i64::from(self.remote.initial_window_size),
            ..Stream::default()
        }
    }

    fn allocate_stream_id(&mut self) -> Result<u32, Refusal> {
        let id = self.next_stream_id;
        if id > MAX_STREAM_ID {
            return Err(Refusal::OutOfStreams);
        }
        self.next_stream_id = id.saturating_add(STREAM_ID_STEP);
        Ok(id)
    }

    /// Open a stream with a request head (clients).
    pub(in crate::modules::http2_shared_vm) fn submit_request(
        &mut self,
        fields: &[Field],
        end_stream: bool,
        want_trailers: bool,
    ) -> Result<u32, Refusal> {
        let id = self.allocate_stream_id()?;
        let mut stream = self.open_stream(StreamPhase::Idle);
        stream.trailers = Trailers::expected(want_trailers);
        self.insert_stream(id, stream);
        self.submit_headers(id, fields, end_stream)?;
        Ok(id)
    }

    /// A head (a response, informational head or request) on an open stream.
    pub(in crate::modules::http2_shared_vm) fn submit_headers(
        &mut self,
        id: u32,
        fields: &[Field],
        end_stream: bool,
    ) -> Result<(), Refusal> {
        let stream = self
            .streams
            .get_mut(&id)
            .filter(|stream| !stream.state.is_local_closed())
            .ok_or(Refusal::StreamClosed)?;
        stream.state = stream.state.send_head();
        if !is_informational(fields) {
            stream.head = SentHead::Sent;
        }
        self.send_block(Kind::Headers, id, &[], fields, end_stream);
        if end_stream {
            self.close_local(id);
        }
        Ok(())
    }

    /// Mark a stream as awaiting trailers once its data drains (`waitForTrailers`).
    pub(in crate::modules::http2_shared_vm) fn want_trailers(&mut self, id: u32) {
        if let Some(stream) = self.streams.get_mut(&id) {
            stream.trailers = Trailers::Wanted;
        }
    }

    /// Trailers ending a stream; an empty list ends it with an empty DATA frame.
    pub(in crate::modules::http2_shared_vm) fn submit_trailers(
        &mut self,
        id: u32,
        fields: &[Field],
    ) -> Result<(), Refusal> {
        let stream = self
            .streams
            .get_mut(&id)
            .filter(|stream| !stream.state.is_local_closed())
            .ok_or(Refusal::StreamClosed)?;
        stream.trailers = Trailers::Unwanted;
        if fields.is_empty() {
            frame::write(&mut self.output, Kind::Data, flags::END_STREAM, id, &[]);
        } else {
            self.send_block(Kind::Headers, id, &[], fields, true);
        }
        self.close_local(id);
        Ok(())
    }

    /// Promise a pushed stream on `parent` (servers); the promised stream is reserved until
    /// its response head is submitted.
    pub(in crate::modules::http2_shared_vm) fn submit_push_promise(
        &mut self,
        parent: u32,
        fields: &[Field],
    ) -> Result<u32, Refusal> {
        if !self
            .streams
            .get(&parent)
            .is_some_and(|stream| !stream.state.is_local_closed())
        {
            return Err(Refusal::StreamClosed);
        }
        let id = self.allocate_stream_id()?;
        let stream = self.open_stream(StreamPhase::ReservedLocal);
        self.insert_stream(id, stream);
        self.send_block(Kind::PushPromise, parent, &id.to_be_bytes(), fields, false);
        Ok(id)
    }

    fn send_block(
        &mut self,
        kind: Kind,
        stream: u32,
        prefix: &[u8],
        fields: &[Field],
        end_stream: bool,
    ) {
        let block = self.encoder.encode(fields);
        let limit = self.remote.max_frame_size as usize;
        let first_room = limit - prefix.len();
        let (first, mut rest) = block.split_at(block.len().min(first_room));
        let mut first_flags = if end_stream { flags::END_STREAM } else { 0 };
        if rest.is_empty() {
            first_flags |= flags::END_HEADERS;
        }
        let mut payload = prefix.to_vec();
        payload.extend_from_slice(first);
        frame::write(&mut self.output, kind, first_flags, stream, &payload);
        while !rest.is_empty() {
            let (part, remaining) = rest.split_at(rest.len().min(limit));
            rest = remaining;
            let continuation_flags = if rest.is_empty() {
                flags::END_HEADERS
            } else {
                0
            };
            frame::write(
                &mut self.output,
                Kind::Continuation,
                continuation_flags,
                stream,
                part,
            );
        }
    }

    /// Queue `bytes` on a stream; a `WriteDone` follows once they are framed.
    pub(in crate::modules::http2_shared_vm) fn write(&mut self, id: u32, bytes: Vec<u8>) {
        match self
            .streams
            .get_mut(&id)
            .filter(|stream| !stream.state.is_local_closed() && stream.ending == Ending::Streaming)
        {
            Some(stream) => stream.queue.push_back(bytes),
            None => self.events.push(Event::WriteDone { stream: id }),
        }
    }

    /// End a stream's sending side once its queued data is framed.
    pub(in crate::modules::http2_shared_vm) fn shutdown(&mut self, id: u32) {
        if let Some(stream) = self.streams.get_mut(&id) {
            stream.ending = Ending::Requested;
        }
    }

    /// Reset a stream once what it queued is framed, as Node purges pending data before
    /// RST_STREAM; a stream that framing closes needs no reset.
    pub(in crate::modules::http2_shared_vm) fn rst_stream(&mut self, id: u32, code: u32) {
        self.flush();
        self.reset(id, code);
    }

    pub(in crate::modules::http2_shared_vm) fn reset(&mut self, id: u32, code: u32) {
        if self.remove_stream(id).is_some() {
            frame::write(
                &mut self.output,
                Kind::RstStream,
                0,
                id,
                &code.to_be_bytes(),
            );
            self.events.push(Event::StreamClosed {
                stream: id,
                code,
                peer_reset: false,
            });
        }
    }

    pub(in crate::modules::http2_shared_vm) fn close_local(&mut self, id: u32) {
        if let Some(stream) = self.streams.get_mut(&id) {
            stream.state = stream.state.close_local();
        }
        self.close_if_done(id);
    }

    pub(in crate::modules::http2_shared_vm) fn close_if_done(&mut self, id: u32) {
        if self
            .streams
            .get(&id)
            .is_some_and(|stream| stream.state == StreamPhase::Closed)
        {
            self.remove_stream(id);
            self.events.push(Event::StreamClosed {
                stream: id,
                code: ErrorCode::NoError as u32,
                peer_reset: false,
            });
        }
    }
}
