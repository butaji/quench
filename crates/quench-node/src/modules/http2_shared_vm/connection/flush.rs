//! Framing queued stream data as the send windows allow, and ending streams whose sending
//! side is done.

use super::*;

/// What one flush step leaves its stream to do.
enum Flush {
    /// Nothing more may be framed now.
    Stop,
    /// The stream may take another step.
    Next,
    /// The stream's sending side ended, so it closes.
    Close,
}

impl Connection {
    /// Frame queued data as the windows allow, ending streams whose shutdown was requested.
    pub(super) fn flush(&mut self) {
        if self.shutdown.terminated() {
            return;
        }
        for id in self.opened.clone() {
            self.flush_stream(id);
        }
    }

    fn flush_stream(&mut self, id: u32) {
        let max_frame = i64::from(self.remote.max_frame_size);
        while self.flush_step(id, max_frame) {}
    }

    /// One step of flushing stream `id`; returns whether the stream may take another.
    fn flush_step(&mut self, id: u32, max_frame: i64) -> bool {
        let Some(stream) = self.streams.get_mut(&id) else {
            return false;
        };
        if stream.state.is_local_closed() || stream.head == SentHead::Unsent {
            return false;
        }
        let step = if stream.queue.is_empty() {
            drain(stream, id, &mut self.output, &mut self.events)
        } else {
            frame_chunk(
                stream,
                id,
                max_frame,
                &mut self.send_window,
                &mut self.output,
                &mut self.events,
            )
        };
        match step {
            Flush::Next => true,
            Flush::Stop => false,
            Flush::Close => {
                self.close_local(id);
                false
            }
        }
    }
}

/// A drained queue: a stream awaiting trailers asks for them once; otherwise its END_STREAM
/// is framed and it closes.
fn drain(stream: &mut Stream, id: u32, output: &mut Vec<u8>, events: &mut Vec<Event>) -> Flush {
    if stream.ending == Ending::Streaming {
        return Flush::Stop;
    }
    match stream.trailers {
        Trailers::Unwanted => {}
        Trailers::Wanted => {
            stream.trailers = Trailers::Asked;
            events.push(Event::WantTrailers { stream: id });
            return Flush::Stop;
        }
        Trailers::Asked => return Flush::Stop,
    }
    frame::write(output, Kind::Data, flags::END_STREAM, id, &[]);
    Flush::Close
}

/// Frames as much of the stream's first queued chunk as its window, the connection window
/// and the frame size allow.
fn frame_chunk(
    stream: &mut Stream,
    id: u32,
    max_frame: i64,
    connection_window: &mut i64,
    output: &mut Vec<u8>,
    events: &mut Vec<Event>,
) -> Flush {
    let remaining = stream.queue[0].len() - stream.sent_of_first;
    if remaining == 0 {
        pop_chunk(stream, id, events);
        return Flush::Next;
    }
    let allowed = stream.send_window.min(*connection_window).min(max_frame);
    if allowed <= 0 {
        return Flush::Stop;
    }
    let length = remaining.min(allowed as usize);
    let finishes_chunk = length == remaining;
    let last = finishes_chunk && ends_data(stream);
    let start = stream.sent_of_first;
    let data_flags = if last { flags::END_STREAM } else { 0 };
    frame::write(
        output,
        Kind::Data,
        data_flags,
        id,
        &stream.queue[0][start..start + length],
    );
    stream.send_window -= length as i64;
    *connection_window -= length as i64;
    if finishes_chunk {
        pop_chunk(stream, id, events);
    } else {
        stream.sent_of_first += length;
    }
    if last {
        Flush::Close
    } else {
        Flush::Next
    }
}

/// Whether the stream's only queued chunk is the last data it sends before END_STREAM.
fn ends_data(stream: &Stream) -> bool {
    stream.queue.len() == 1
        && stream.ending == Ending::Requested
        && stream.trailers == Trailers::Unwanted
}

/// A chunk framed in full leaves the queue, announced by WriteDone.
fn pop_chunk(stream: &mut Stream, id: u32, events: &mut Vec<Event>) {
    stream.queue.pop_front();
    stream.sent_of_first = 0;
    events.push(Event::WriteDone { stream: id });
}
