//! The close state of a duplex endpoint: which of its two directions have closed. HTTP/2
//! streams and message ports both track it.

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum HalfClose {
    #[default]
    Open,
    LocalClosed,
    RemoteClosed,
    Closed,
}

impl HalfClose {
    pub(crate) fn close_local(self) -> Self {
        match self {
            Self::Open => Self::LocalClosed,
            Self::RemoteClosed => Self::Closed,
            Self::LocalClosed | Self::Closed => self,
        }
    }

    pub(crate) fn close_remote(self) -> Self {
        match self {
            Self::Open => Self::RemoteClosed,
            Self::LocalClosed => Self::Closed,
            Self::RemoteClosed | Self::Closed => self,
        }
    }

    pub(crate) fn is_local_closed(self) -> bool {
        matches!(self, Self::LocalClosed | Self::Closed)
    }

    pub(crate) fn is_remote_closed(self) -> bool {
        matches!(self, Self::RemoteClosed | Self::Closed)
    }
}
