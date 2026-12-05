//! Moving bytes through a channel: writing the queued frames, reading the socket, and
//! splitting the received input into frames, with what each step completes.
use super::channel::{IpcChannel, Phase};
use super::*;
#[cfg(unix)]
use std::os::fd::{AsFd, OwnedFd};

const SOCKET_READ_CHUNK_BYTES: usize = 16 * 1024;

/// What one progress pass of a channel hands to the loop.
pub(super) struct Progress {
    pub(super) frames: Vec<Frame>,
    pub(super) callbacks: Vec<(RootId, bool)>,
    #[cfg(unix)]
    pub(super) close_handles: Vec<(RootId, bool)>,
    pub(super) disconnected: bool,
}

/// One complete frame's payload and the descriptor that arrived with its bytes.
pub(super) struct Frame {
    pub(super) bytes: Vec<u8>,
    #[cfg(unix)]
    pub(super) descriptor: Option<OwnedFd>,
}

impl IpcChannel {
    /// Writes queued frames while the socket takes them. A completed write reports its
    /// callback, and its transferred handle is queued to close.
    pub(super) fn send_queued(&mut self) -> (Vec<(RootId, bool)>, Vec<(RootId, bool)>) {
        #[cfg(unix)]
        {
            let mut callbacks = Vec::new();
            let mut close_handles = Vec::new();
            self.write_queued(&mut callbacks, &mut close_handles);
            (callbacks, close_handles)
        }
        #[cfg(not(unix))]
        (Vec::new(), Vec::new())
    }

    /// Writes queued frames until the socket would block or the channel closes.
    #[cfg(unix)]
    fn write_queued(
        &mut self,
        callbacks: &mut Vec<(RootId, bool)>,
        close_handles: &mut Vec<(RootId, bool)>,
    ) {
        while !self.closed() {
            let Some(write) = self.writes.front_mut() else {
                break;
            };
            let socket = self.phase.socket().expect("open IPC transport");
            match write
                .descriptor
                .send(socket.as_fd(), &write.bytes[write.offset..])
            {
                Ok(0) => {
                    self.close();
                    break;
                }
                Ok(length) => {
                    write.offset += length;
                    if write.offset == write.bytes.len() {
                        self.complete_front_write(callbacks, close_handles);
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => {
                    self.close();
                    break;
                }
            }
        }
    }

    /// Pops the front write, which has been sent in full: its callback reports success and its
    /// transferred handle is queued to close.
    #[cfg(unix)]
    fn complete_front_write(
        &mut self,
        callbacks: &mut Vec<(RootId, bool)>,
        close_handles: &mut Vec<(RootId, bool)>,
    ) {
        let write = self.writes.pop_front().expect("completed IPC write");
        if let Some(handle) = write.close_after_send {
            close_handles.push((handle, true));
        }
        if let Some(callback) = write.callback {
            callbacks.push((callback, false));
        }
    }

    /// Fails every queued write of a closed channel: each callback reports the failure, and
    /// each transferred handle returns unsent.
    pub(super) fn fail_queued(&mut self) -> (Vec<(RootId, bool)>, Vec<(RootId, bool)>) {
        let mut callbacks = Vec::new();
        #[cfg(unix)]
        let mut close_handles = Vec::new();
        while let Some(write) = self.writes.pop_front() {
            #[cfg(unix)]
            if let Some(handle) = write.close_after_send {
                close_handles.push((handle, false));
            }
            if let Some(callback) = write.callback {
                callbacks.push((callback, true));
            }
        }
        #[cfg(unix)]
        return (callbacks, close_handles);
        #[cfg(not(unix))]
        (callbacks, Vec::new())
    }

    pub(super) fn flush(&mut self) -> (Vec<(RootId, bool)>, Vec<(RootId, bool)>) {
        let (mut callbacks, mut close_handles) = self.send_queued();
        if self.closed() {
            let (failed, failed_handles) = self.fail_queued();
            callbacks.extend(failed);
            close_handles.extend(failed_handles);
        }
        (callbacks, close_handles)
    }

    /// Reads from the socket until it would block or ends, keeping each received
    /// descriptor with the input offset its bytes arrived at.
    #[cfg(unix)]
    fn read_available(&mut self) {
        let mut bytes = [0; SOCKET_READ_CHUNK_BYTES];
        while !self.closed() {
            let socket = self.phase.socket().expect("open IPC transport");
            match crate::modules::unix_rights::receive(socket.as_fd(), &mut bytes) {
                Ok(received) if received.bytes == 0 => {
                    self.close();
                    break;
                }
                Ok(received) => {
                    if let Some(descriptor) = received.descriptor {
                        self.input_descriptors
                            .push_back((self.input.len(), descriptor));
                    }
                    self.input.extend_from_slice(&bytes[..received.bytes]);
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => {
                    self.close();
                    break;
                }
            }
        }
    }

    /// The descriptor that arrived within the frame occupying `start..start + size`, if any.
    #[cfg(unix)]
    fn frame_descriptor(&mut self, start: usize, size: usize) -> Option<OwnedFd> {
        self.input_descriptors
            .front()
            .is_some_and(|(offset, _)| *offset >= start && *offset < start + size)
            .then(|| {
                self.input_descriptors
                    .pop_front()
                    .map(|(_, descriptor)| descriptor)
            })
            .flatten()
    }

    /// Splits every complete frame off the input and drops the consumed bytes.
    fn take_frames(&mut self) -> Vec<Frame> {
        let mut frames = Vec::new();
        let mut start = 0;
        while let Some((size, payload)) = self.serialization.frame(&self.input[start..]) {
            frames.push(Frame {
                bytes: self.input[start + payload.start..start + payload.end].to_vec(),
                #[cfg(unix)]
                descriptor: self.frame_descriptor(start, size),
            });
            start += size;
        }
        if start != 0 {
            self.input.drain(..start);
            #[cfg(unix)]
            for (offset, _) in &mut self.input_descriptors {
                *offset = offset.saturating_sub(start);
            }
        }
        frames
    }

    pub(super) fn progress(&mut self) -> Progress {
        let mut callbacks = self.completed.drain(..).collect::<Vec<_>>();
        let (flush_callbacks, close_handles) = self.flush();
        callbacks.extend(flush_callbacks);
        #[cfg(not(unix))]
        drop(close_handles);
        #[cfg(unix)]
        self.read_available();
        if matches!(self.phase, Phase::Disconnecting(_)) && self.writes.is_empty() {
            self.close();
        }
        let frames = self.take_frames();
        let mut result = Progress {
            frames,
            callbacks,
            #[cfg(unix)]
            close_handles,
            disconnected: false,
        };
        if self.closed() {
            let (failed, failed_handles) = self.fail_queued();
            result.callbacks.extend(failed);
            #[cfg(unix)]
            result.close_handles.extend(failed_handles);
            #[cfg(not(unix))]
            drop(failed_handles);
            if !self.disconnected {
                self.disconnected = true;
                result.disconnected = true;
            }
        }
        result
    }
}
