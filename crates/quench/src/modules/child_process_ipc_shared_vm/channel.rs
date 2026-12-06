//! One IPC channel: its transport and phase, the writes queued on it, the input it has
//! received, and its reference state.
use super::*;

const SEND_QUEUE_HIGH_WATER_MARK: usize = 128 * 1024;

pub(super) struct Transport {
    #[cfg(unix)]
    pub(super) socket: std::os::unix::net::UnixStream,
}

pub(super) enum Phase {
    Open(Transport),
    Disconnecting(Transport),
    Closed,
}

impl Phase {
    #[cfg(unix)]
    pub(super) fn socket(&mut self) -> Option<&mut std::os::unix::net::UnixStream> {
        match self {
            Self::Open(transport) | Self::Disconnecting(transport) => Some(&mut transport.socket),
            Self::Closed => None,
        }
    }
}

pub(super) struct PendingWrite {
    pub(super) bytes: Vec<u8>,
    pub(super) offset: usize,
    pub(super) callback: Option<RootId>,
    #[cfg(unix)]
    pub(super) descriptor: crate::modules::unix_rights::PendingHandle,
    #[cfg(unix)]
    pub(super) close_after_send: Option<RootId>,
}

/// Parent channels start referenced. Child channels instead derive their
/// implicit references from process message/disconnect listeners.
pub(super) enum CountedReferences {
    Parent { count: f64, referenced: bool },
    Process { count: f64 },
}

impl CountedReferences {
    pub(super) fn change(&mut self, add: bool) {
        let delta = if add { 1.0 } else { -1.0 };
        match self {
            Self::Parent { count, referenced } => {
                *count += delta;
                if add && *count == 1.0 {
                    *referenced = true;
                } else if !add && *count == 0.0 {
                    *referenced = false;
                }
            }
            Self::Process { count } => *count += delta,
        }
    }

    pub(super) fn referenced(&self) -> bool {
        match self {
            Self::Parent { referenced, .. } => *referenced,
            Self::Process { count } => *count > 0.0,
        }
    }
}

pub(crate) struct IpcChannel {
    pub(super) phase: Phase,
    pub(super) serialization: Serialization,
    pub(super) input: Vec<u8>,
    #[cfg(unix)]
    pub(super) input_descriptors: VecDeque<(usize, OwnedFd)>,
    pub(super) writes: VecDeque<PendingWrite>,
    pub(super) completed: VecDeque<(RootId, bool)>,
    pub(super) reference: Option<bool>,
    pub(super) counted_references: CountedReferences,
    pub(super) disconnected: bool, // AUDIT(TOD-2543 #56b) open work order (do it, then delete this comment; never delete it unfixed): replace with Phase::Closed { reported: bool } and delete this bool.
}

impl IpcChannel {
    pub(super) fn take_socket(&mut self) -> Option<std::os::unix::net::UnixStream> {
        self.disconnected = true;
        match std::mem::replace(&mut self.phase, Phase::Closed) {
            Phase::Open(transport) | Phase::Disconnecting(transport) => Some(transport.socket),
            Phase::Closed => None,
        }
    }
    pub(crate) fn parent_has_work(&self) -> bool {
        !self.closed()
            && (!self.writes.is_empty()
                || !self.completed.is_empty()
                || matches!(self.phase, Phase::Disconnecting(_))
                || self
                    .reference
                    .unwrap_or_else(|| self.counted_references.referenced()))
    }

    #[cfg(unix)]
    pub(crate) fn new(
        socket: std::os::unix::net::UnixStream,
        serialization: Serialization,
    ) -> Self {
        Self {
            phase: Phase::Open(Transport { socket }),
            serialization,
            input: Vec::new(),
            input_descriptors: VecDeque::new(),
            writes: VecDeque::new(),
            completed: VecDeque::new(),
            reference: None,
            counted_references: CountedReferences::Parent {
                count: 0.0,
                referenced: true,
            },
            disconnected: false,
        }
    }
    pub(crate) fn closed(&self) -> bool {
        matches!(self.phase, Phase::Closed)
    }
    pub(super) fn connected(&self) -> bool {
        matches!(self.phase, Phase::Open(_))
    }
    pub(super) fn enqueue(
        &mut self,
        bytes: Vec<u8>,
        callback: Option<RootId>,
        #[cfg(unix)] descriptor: Option<OwnedFd>,
        #[cfg(unix)] close_after_send: Option<RootId>,
    ) {
        self.writes.push_back(PendingWrite {
            bytes,
            offset: 0,
            callback,
            #[cfg(unix)]
            descriptor: crate::modules::unix_rights::PendingHandle::from_optional(descriptor),
            #[cfg(unix)]
            close_after_send,
        });
    }
    #[cfg(unix)]
    pub(super) fn fd(&self) -> i32 {
        use std::os::fd::AsRawFd;
        match &self.phase {
            Phase::Open(transport) | Phase::Disconnecting(transport) => {
                transport.socket.as_raw_fd()
            }
            Phase::Closed => -1,
        }
    }
    #[cfg(not(unix))]
    pub(super) fn fd(&self) -> i32 {
        -1
    }
    pub(super) fn close(&mut self) {
        self.phase = Phase::Closed;
    }
    pub(super) fn below_high_water_mark(&self) -> bool {
        self.writes
            .iter()
            .map(|write| write.bytes.len() - write.offset)
            .sum::<usize>()
            < SEND_QUEUE_HIGH_WATER_MARK
    }
}

impl Drop for IpcChannel {
    fn drop(&mut self) {
        self.close();
    }
}
