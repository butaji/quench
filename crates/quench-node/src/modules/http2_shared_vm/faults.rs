//! The errors `http2` raises (lib/internal/errors.js's `ERR_HTTP2_*` and the generic ones
//! its validators share), each as its code, class and message template.

use crate::modules::js::{Context, Outcome};
use crate::modules::node_errors_shared_vm::ErrorClass;
use crate::modules::node_errors_shared_vm::build_coded;
use crate::modules::node_errors_shared_vm::codes::Code;
use quench_runtime::RootedError;

#[path = "faults/specs.rs"]
mod specs;

#[derive(Clone, Copy)]
pub(super) enum Fault {
    AltsvcInvalidOrigin,
    AltsvcLength,
    ConnectAuthority,
    ConnectPath,
    ConnectScheme,
    GoawaySession,
    HeadersAfterRespond,
    HeadersSent,
    HeaderSingleValue,
    InfoStatusNotAllowed,
    InvalidConnectionHeaders,
    InvalidHeaderValue,
    InvalidInfoStatus,
    InvalidOrigin,
    InvalidPackedSettingsLength,
    InvalidPseudoheader,
    InvalidSession,
    InvalidSettingValue,
    InvalidSettingRange,
    InvalidStream,
    MaxPendingSettingsAck,
    NestedPush,
    NoSocketManipulation,
    OriginLength,
    OutOfStreams,
    PayloadForbidden,
    PingCancel,
    PingLength,
    PseudoheaderNotAllowed,
    PushDisabled,
    SendFile,
    SendFileNoSeek,
    SessionError,
    SettingsCancel,
    SocketBound,
    SocketUnbound,
    Status101,
    StatusInvalid,
    StreamCancel,
    StreamError,
    TooManyCustomSettings,
    TrailersAlreadySent,
    TrailersNotReady,
    UnsupportedProtocol,
    StreamWriteAfterEnd,
    SocketClosed,
    /// nghttp2's own failures (`NghttpError`).
    Nghttp,
}

impl Fault {
    fn spec(self) -> (Code, ErrorClass, &'static str) {
        specs::FAULT_SPECS[self as usize]
    }

    /// The error, its template's `%s` placeholders filled by `values` in order.
    pub(super) fn error(self, c: &mut Context<'_>, values: &[&str]) -> Outcome {
        let (code, class, template) = self.spec();
        let mut message = String::with_capacity(template.len());
        let mut values = values.iter();
        let mut parts = template.split("%s");
        message.push_str(parts.next().unwrap_or_default());
        for part in parts {
            message.push_str(values.next().copied().unwrap_or_default());
            message.push_str(part);
        }
        build_coded(c, class, code, &message)
    }

    pub(super) fn throw(self, c: &mut Context<'_>, values: &[&str]) -> RootedError {
        match self.error(c, values) {
            Ok(error) => c.throw(error),
            Err(error) => error,
        }
    }
}

/// nghttp2's error numbers this implementation reports, with nghttp2's messages.
#[derive(Clone, Copy)]
pub(super) enum NghttpCode {
    Protocol = -505,
    BadClientMagic = -903,
}

impl NghttpCode {
    fn message(self) -> &'static str {
        match self {
            Self::Protocol => "Protocol error",
            Self::BadClientMagic => "Received bad client magic byte string",
        }
    }

    /// Node's `NghttpError`: the message, `code` ERR_HTTP2_ERROR and `errno`.
    pub(super) fn error(self, c: &mut Context<'_>) -> Outcome {
        let error = Fault::Nghttp.error(c, &[self.message()])?;
        let errno = c.number(f64::from(self as i32));
        c.assign_named_property_rooted(error, quench_runtime::static_name!("errno"), errno)?;
        Ok(error)
    }
}
