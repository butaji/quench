//! The numbers `Http2Session.state` and `Http2Stream.state` report, read from the
//! connection's counters.

use super::*;

impl Connection {
    pub(in crate::modules::http2_shared_vm) fn session_state(&self) -> SessionState {
        SessionState {
            effective_local_window_size: self.recv_window as f64,
            effective_recv_data_length: self.recv_unacked as f64,
            next_stream_id: f64::from(self.next_stream_id),
            local_window_size: (self.recv_window - self.recv_unacked) as f64,
            last_proc_stream_id: f64::from(self.last_peer_stream),
            remote_window_size: self.send_window as f64,
            outbound_queue_size: self
                .streams
                .values()
                .map(|stream| stream.queue.len())
                .sum::<usize>() as f64,
            deflate_dynamic_table_size: self.encoder.table_size() as f64,
            inflate_dynamic_table_size: self.decoder.table_size() as f64,
        }
    }

    pub(in crate::modules::http2_shared_vm) fn stream_state(&self, id: u32) -> StreamState {
        let Some(stream) = self.streams.get(&id) else {
            return StreamState {
                phase: StreamPhase::Closed,
                local_close: true,
                remote_close: true,
                local_window_size: 0.0,
            };
        };
        let phase = match (stream.reserved_local, stream.promised, stream.close) {
            (true, _, _) => StreamPhase::ReservedLocal,
            (_, true, _) => StreamPhase::ReservedRemote,
            (_, _, HalfClose::LocalClosed | HalfClose::Closed) => StreamPhase::HalfClosedLocal,
            (_, _, HalfClose::RemoteClosed) => StreamPhase::HalfClosedRemote,
            (_, _, HalfClose::Open) => StreamPhase::Open,
        };
        StreamState {
            phase,
            local_close: stream.close.is_local_closed(),
            remote_close: stream.close.is_remote_closed(),
            local_window_size: (i64::from(self.local.initial_window_size) - stream.recv_unacked)
                as f64,
        }
    }
}
