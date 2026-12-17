//! The code, class and message template of each fault, in declaration order
//! of `Fault`: `Fault::spec` indexes this table by discriminant.

use crate::modules::node_errors_shared_vm::codes::Code;
use crate::modules::node_errors_shared_vm::ErrorClass::{self, Error, RangeError, TypeError};

pub(super) const FAULT_SPECS: [(Code, ErrorClass, &str); 47] = [
    (
        crate::modules::codes::HTTP2_ALTSVC_INVALID_ORIGIN,
        TypeError,
        "HTTP/2 ALTSVC frames require a valid origin",
    ),
    (
        crate::modules::codes::HTTP2_ALTSVC_LENGTH,
        TypeError,
        "HTTP/2 ALTSVC frames are limited to 16382 bytes",
    ),
    (
        crate::modules::codes::HTTP2_CONNECT_AUTHORITY,
        Error,
        ":authority header is required for CONNECT requests",
    ),
    (
        crate::modules::codes::HTTP2_CONNECT_PATH,
        Error,
        "The :path header is forbidden for CONNECT requests",
    ),
    (
        crate::modules::codes::HTTP2_CONNECT_SCHEME,
        Error,
        "The :scheme header is forbidden for CONNECT requests",
    ),
    (
        crate::modules::codes::HTTP2_GOAWAY_SESSION,
        Error,
        "New streams cannot be created after receiving a GOAWAY",
    ),
    (
        crate::modules::codes::HTTP2_HEADERS_AFTER_RESPOND,
        Error,
        "Cannot specify additional headers after response initiated",
    ),
    (
        crate::modules::codes::HTTP2_HEADERS_SENT,
        Error,
        "Response has already been initiated.",
    ),
    (
        crate::modules::codes::HTTP2_HEADER_SINGLE_VALUE,
        TypeError,
        "Header field \"%s\" must only have a single value",
    ),
    (
        crate::modules::codes::HTTP2_INFO_STATUS_NOT_ALLOWED,
        RangeError,
        "Informational status codes cannot be used",
    ),
    (
        crate::modules::codes::HTTP2_INVALID_CONNECTION_HEADERS,
        TypeError,
        "HTTP/1 Connection specific headers are forbidden: \"%s\"",
    ),
    (
        crate::modules::codes::HTTP2_INVALID_HEADER_VALUE,
        TypeError,
        "Invalid value \"%s\" for header \"%s\"",
    ),
    (
        crate::modules::codes::HTTP2_INVALID_INFO_STATUS,
        RangeError,
        "Invalid informational status code: %s",
    ),
    (
        crate::modules::codes::HTTP2_INVALID_ORIGIN,
        TypeError,
        "HTTP/2 ORIGIN frames require a valid origin",
    ),
    (
        crate::modules::codes::HTTP2_INVALID_PACKED_SETTINGS_LENGTH,
        RangeError,
        "Packed settings length must be a multiple of six",
    ),
    (
        crate::modules::codes::HTTP2_INVALID_PSEUDOHEADER,
        TypeError,
        "\"%s\" is an invalid pseudoheader or is used incorrectly",
    ),
    (
        crate::modules::codes::HTTP2_INVALID_SESSION,
        Error,
        "The session has been destroyed",
    ),
    (
        crate::modules::codes::HTTP2_INVALID_SETTING_VALUE,
        TypeError,
        "Invalid value for setting \"%s\": %s",
    ),
    (
        crate::modules::codes::HTTP2_INVALID_SETTING_VALUE,
        RangeError,
        "Invalid value for setting \"%s\": %s",
    ),
    (
        crate::modules::codes::HTTP2_INVALID_STREAM,
        Error,
        "The stream has been destroyed",
    ),
    (
        crate::modules::codes::HTTP2_MAX_PENDING_SETTINGS_ACK,
        Error,
        "Maximum number of pending settings acknowledgements",
    ),
    (
        crate::modules::codes::HTTP2_NESTED_PUSH,
        Error,
        "A push stream cannot initiate another push stream.",
    ),
    (
        crate::modules::codes::HTTP2_NO_SOCKET_MANIPULATION,
        Error,
        "HTTP/2 sockets should not be directly manipulated (e.g. read and written)",
    ),
    (
        crate::modules::codes::HTTP2_ORIGIN_LENGTH,
        TypeError,
        "HTTP/2 ORIGIN frames are limited to 16382 bytes",
    ),
    (
        crate::modules::codes::HTTP2_OUT_OF_STREAMS,
        Error,
        "No stream ID is available because maximum stream ID has been reached",
    ),
    (
        crate::modules::codes::HTTP2_PAYLOAD_FORBIDDEN,
        Error,
        "Responses with %s status must not have a payload",
    ),
    (
        crate::modules::codes::HTTP2_PING_CANCEL,
        Error,
        "HTTP2 ping cancelled",
    ),
    (
        crate::modules::codes::HTTP2_PING_LENGTH,
        RangeError,
        "HTTP2 ping payload must be 8 bytes",
    ),
    (
        crate::modules::codes::HTTP2_PSEUDOHEADER_NOT_ALLOWED,
        TypeError,
        "Cannot set HTTP/2 pseudo-headers",
    ),
    (
        crate::modules::codes::HTTP2_PUSH_DISABLED,
        Error,
        "HTTP/2 client has disabled push streams",
    ),
    (
        crate::modules::codes::HTTP2_SEND_FILE,
        Error,
        "Directories cannot be sent",
    ),
    (
        crate::modules::codes::HTTP2_SEND_FILE_NOSEEK,
        Error,
        "Offset or length can only be specified for regular files",
    ),
    (
        crate::modules::codes::HTTP2_SESSION_ERROR,
        Error,
        "Session closed with error code %s",
    ),
    (
        crate::modules::codes::HTTP2_SETTINGS_CANCEL,
        Error,
        "HTTP2 session settings canceled",
    ),
    (
        crate::modules::codes::HTTP2_SOCKET_BOUND,
        Error,
        "The socket is already bound to an Http2Session",
    ),
    (
        crate::modules::codes::HTTP2_SOCKET_UNBOUND,
        Error,
        "The socket has been disconnected from the Http2Session",
    ),
    (
        crate::modules::codes::HTTP2_STATUS_101,
        Error,
        "HTTP status code 101 (Switching Protocols) is forbidden in HTTP/2",
    ),
    (
        crate::modules::codes::HTTP2_STATUS_INVALID,
        RangeError,
        "Invalid status code: %s",
    ),
    (
        crate::modules::codes::HTTP2_STREAM_CANCEL,
        Error,
        "The pending stream has been canceled%s",
    ),
    (
        crate::modules::codes::HTTP2_STREAM_ERROR,
        Error,
        "Stream closed with error code %s",
    ),
    (
        crate::modules::codes::HTTP2_TOO_MANY_CUSTOM_SETTINGS,
        Error,
        "Number of custom settings exceeds MAX_ADDITIONAL_SETTINGS",
    ),
    (
        crate::modules::codes::HTTP2_TRAILERS_ALREADY_SENT,
        Error,
        "Trailing headers have already been sent",
    ),
    (
        crate::modules::codes::HTTP2_TRAILERS_NOT_READY,
        Error,
        "Trailing headers cannot be sent until after the wantTrailers event is emitted",
    ),
    (
        crate::modules::codes::HTTP2_UNSUPPORTED_PROTOCOL,
        Error,
        "protocol \"%s\" is unsupported.",
    ),
    (
        crate::modules::codes::STREAM_WRITE_AFTER_END,
        Error,
        "write after end",
    ),
    (
        crate::modules::codes::SOCKET_CLOSED,
        Error,
        "Socket is closed",
    ),
    (crate::modules::codes::HTTP2_ERROR, Error, "%s"),
];
