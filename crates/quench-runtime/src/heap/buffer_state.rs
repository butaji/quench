//! The state of an ArrayBuffer or SharedArrayBuffer: one value, so only the combinations the
//! spec allows are representable. The bytes themselves live beside it (`Cell::ArrayBuffer`).

/// What an ArrayBuffer or SharedArrayBuffer is at present.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferState {
    /// A fixed-length ArrayBuffer.
    Fixed,
    /// A fixed-length ArrayBuffer made immutable by `transferToImmutable`. Such a buffer is
    /// never detached.
    Immutable,
    /// A resizable ArrayBuffer that may grow to `max_byte_length` bytes.
    Resizable { max_byte_length: usize },
    /// A fixed-length SharedArrayBuffer.
    Shared,
    /// A growable SharedArrayBuffer that may grow to `max_byte_length` bytes.
    Growable { max_byte_length: usize },
    /// A detached ArrayBuffer. It keeps the resizability it had: `resizable_max` is its maximum
    /// byte length when it was resizable.
    Detached { resizable_max: Option<usize> },
}

impl BufferState {
    /// The state of a new buffer: shared or not, and its maximum byte length when it may grow.
    #[inline]
    pub fn new(shared: bool, max_byte_length: Option<usize>) -> Self {
        match (shared, max_byte_length) {
            (false, None) => Self::Fixed,
            (false, Some(max_byte_length)) => Self::Resizable { max_byte_length },
            (true, None) => Self::Shared,
            (true, Some(max_byte_length)) => Self::Growable { max_byte_length },
        }
    }

    /// The state a snapshot's flags name, `None` for a combination no buffer reaches.
    pub fn from_flags(
        shared: bool,
        detached: bool,
        resizable_max: Option<usize>,
        immutable: bool,
    ) -> Option<Self> {
        match (shared, detached, resizable_max, immutable) {
            (false, false, None, false) => Some(Self::Fixed),
            (false, false, None, true) => Some(Self::Immutable),
            (false, false, Some(max_byte_length), false) => Some(Self::Resizable { max_byte_length }),
            (true, false, None, false) => Some(Self::Shared),
            (true, false, Some(max_byte_length), false) => Some(Self::Growable { max_byte_length }),
            (false, true, resizable_max, false) => Some(Self::Detached { resizable_max }),
            _ => None,
        }
    }

    /// Whether this is a SharedArrayBuffer, fixed or growable.
    #[inline]
    pub fn shared(self) -> bool {
        matches!(self, Self::Shared | Self::Growable { .. })
    }

    /// Whether the buffer was detached.
    #[inline]
    pub fn detached(self) -> bool {
        matches!(self, Self::Detached { .. })
    }

    /// Whether the buffer is immutable.
    #[inline]
    pub fn immutable(self) -> bool {
        matches!(self, Self::Immutable)
    }

    /// The maximum byte length of a resizable or growable buffer, `None` when it is fixed.
    #[inline]
    pub fn max_byte_length(self) -> Option<usize> {
        match self {
            Self::Resizable { max_byte_length } | Self::Growable { max_byte_length } => {
                Some(max_byte_length)
            }
            Self::Detached { resizable_max } => resizable_max,
            Self::Fixed | Self::Immutable | Self::Shared => None,
        }
    }

    /// Whether the buffer may change length: resizable, or growable when shared.
    #[inline]
    pub fn resizable(self) -> bool {
        self.max_byte_length().is_some()
    }

    /// The state DetachArrayBuffer leaves: the bytes are released, and the resizability stays.
    #[inline]
    pub fn detach(self) -> Self {
        Self::Detached {
            resizable_max: self.max_byte_length(),
        }
    }
}
