//! `http2.constants` (internalBinding('http2').constants), in Node's order: protocol
//! values read from the framing and connection layers that own them, the rest as data.

use super::connection::{Settings, StreamPhase};
use super::frame::{self, ErrorCode, SettingId, flags};
use super::session::SessionType;

#[derive(Clone, Copy)]
pub(super) enum Constant {
    Number(f64),
    Text(&'static str),
}

pub(super) const CONSTANTS: [(&str, Constant); 240] = [
    ("NGHTTP2_ERR_FRAME_SIZE_ERROR", Constant::Number(-522.0)),
    (
        "NGHTTP2_SESSION_SERVER",
        Constant::Number(SessionType::Server as u8 as f64),
    ),
    (
        "NGHTTP2_SESSION_CLIENT",
        Constant::Number(SessionType::Client as u8 as f64),
    ),
    (
        "NGHTTP2_STREAM_STATE_IDLE",
        Constant::Number(StreamPhase::Idle as u8 as f64),
    ),
    (
        "NGHTTP2_STREAM_STATE_OPEN",
        Constant::Number(StreamPhase::Open as u8 as f64),
    ),
    (
        "NGHTTP2_STREAM_STATE_RESERVED_LOCAL",
        Constant::Number(StreamPhase::ReservedLocal as u8 as f64),
    ),
    (
        "NGHTTP2_STREAM_STATE_RESERVED_REMOTE",
        Constant::Number(StreamPhase::ReservedRemote as u8 as f64),
    ),
    (
        "NGHTTP2_STREAM_STATE_HALF_CLOSED_LOCAL",
        Constant::Number(StreamPhase::HalfClosedLocal as u8 as f64),
    ),
    (
        "NGHTTP2_STREAM_STATE_HALF_CLOSED_REMOTE",
        Constant::Number(StreamPhase::HalfClosedRemote as u8 as f64),
    ),
    (
        "NGHTTP2_STREAM_STATE_CLOSED",
        Constant::Number(StreamPhase::Closed as u8 as f64),
    ),
    ("NGHTTP2_FLAG_NONE", Constant::Number(0.0)),
    (
        "NGHTTP2_FLAG_END_STREAM",
        Constant::Number(flags::END_STREAM as f64),
    ),
    (
        "NGHTTP2_FLAG_END_HEADERS",
        Constant::Number(flags::END_HEADERS as f64),
    ),
    ("NGHTTP2_FLAG_ACK", Constant::Number(flags::ACK as f64)),
    (
        "NGHTTP2_FLAG_PADDED",
        Constant::Number(flags::PADDED as f64),
    ),
    (
        "NGHTTP2_FLAG_PRIORITY",
        Constant::Number(flags::PRIORITY as f64),
    ),
    (
        "DEFAULT_SETTINGS_HEADER_TABLE_SIZE",
        Constant::Number(Settings::INITIAL.header_table_size as f64),
    ),
    (
        "DEFAULT_SETTINGS_ENABLE_PUSH",
        Constant::Number(Settings::INITIAL.enable_push as u8 as f64),
    ),
    (
        "DEFAULT_SETTINGS_MAX_CONCURRENT_STREAMS",
        Constant::Number(Settings::INITIAL.max_concurrent_streams as f64),
    ),
    (
        "DEFAULT_SETTINGS_INITIAL_WINDOW_SIZE",
        Constant::Number(Settings::INITIAL.initial_window_size as f64),
    ),
    (
        "DEFAULT_SETTINGS_MAX_FRAME_SIZE",
        Constant::Number(Settings::INITIAL.max_frame_size as f64),
    ),
    (
        "DEFAULT_SETTINGS_MAX_HEADER_LIST_SIZE",
        Constant::Number(super::DEFAULT_MAX_HEADER_LIST_SIZE as f64),
    ),
    (
        "DEFAULT_SETTINGS_ENABLE_CONNECT_PROTOCOL",
        Constant::Number(Settings::INITIAL.enable_connect_protocol as u8 as f64),
    ),
    (
        "MAX_MAX_FRAME_SIZE",
        Constant::Number(frame::MAX_MAX_FRAME_SIZE as f64),
    ),
    (
        "MIN_MAX_FRAME_SIZE",
        Constant::Number(frame::MIN_MAX_FRAME_SIZE as f64),
    ),
    (
        "MAX_INITIAL_WINDOW_SIZE",
        Constant::Number(frame::MAX_WINDOW as f64),
    ),
    (
        "NGHTTP2_SETTINGS_HEADER_TABLE_SIZE",
        Constant::Number(SettingId::HeaderTableSize as u16 as f64),
    ),
    (
        "NGHTTP2_SETTINGS_ENABLE_PUSH",
        Constant::Number(SettingId::EnablePush as u16 as f64),
    ),
    (
        "NGHTTP2_SETTINGS_MAX_CONCURRENT_STREAMS",
        Constant::Number(SettingId::MaxConcurrentStreams as u16 as f64),
    ),
    (
        "NGHTTP2_SETTINGS_INITIAL_WINDOW_SIZE",
        Constant::Number(SettingId::InitialWindowSize as u16 as f64),
    ),
    (
        "NGHTTP2_SETTINGS_MAX_FRAME_SIZE",
        Constant::Number(SettingId::MaxFrameSize as u16 as f64),
    ),
    (
        "NGHTTP2_SETTINGS_MAX_HEADER_LIST_SIZE",
        Constant::Number(SettingId::MaxHeaderListSize as u16 as f64),
    ),
    (
        "NGHTTP2_SETTINGS_ENABLE_CONNECT_PROTOCOL",
        Constant::Number(SettingId::EnableConnectProtocol as u16 as f64),
    ),
    ("PADDING_STRATEGY_NONE", Constant::Number(0.0)),
    ("PADDING_STRATEGY_ALIGNED", Constant::Number(1.0)),
    ("PADDING_STRATEGY_MAX", Constant::Number(2.0)),
    ("PADDING_STRATEGY_CALLBACK", Constant::Number(1.0)),
    (
        "NGHTTP2_NO_ERROR",
        Constant::Number(ErrorCode::NoError as u32 as f64),
    ),
    (
        "NGHTTP2_PROTOCOL_ERROR",
        Constant::Number(ErrorCode::ProtocolError as u32 as f64),
    ),
    (
        "NGHTTP2_INTERNAL_ERROR",
        Constant::Number(ErrorCode::InternalError as u32 as f64),
    ),
    (
        "NGHTTP2_FLOW_CONTROL_ERROR",
        Constant::Number(ErrorCode::FlowControlError as u32 as f64),
    ),
    (
        "NGHTTP2_SETTINGS_TIMEOUT",
        Constant::Number(ErrorCode::SettingsTimeout as u32 as f64),
    ),
    (
        "NGHTTP2_STREAM_CLOSED",
        Constant::Number(ErrorCode::StreamClosed as u32 as f64),
    ),
    (
        "NGHTTP2_FRAME_SIZE_ERROR",
        Constant::Number(ErrorCode::FrameSizeError as u32 as f64),
    ),
    (
        "NGHTTP2_REFUSED_STREAM",
        Constant::Number(ErrorCode::RefusedStream as u32 as f64),
    ),
    (
        "NGHTTP2_CANCEL",
        Constant::Number(ErrorCode::Cancel as u32 as f64),
    ),
    (
        "NGHTTP2_COMPRESSION_ERROR",
        Constant::Number(ErrorCode::CompressionError as u32 as f64),
    ),
    (
        "NGHTTP2_CONNECT_ERROR",
        Constant::Number(ErrorCode::ConnectError as u32 as f64),
    ),
    (
        "NGHTTP2_ENHANCE_YOUR_CALM",
        Constant::Number(ErrorCode::EnhanceYourCalm as u32 as f64),
    ),
    (
        "NGHTTP2_INADEQUATE_SECURITY",
        Constant::Number(ErrorCode::InadequateSecurity as u32 as f64),
    ),
    (
        "NGHTTP2_HTTP_1_1_REQUIRED",
        Constant::Number(ErrorCode::Http11Required as u32 as f64),
    ),
    ("NGHTTP2_DEFAULT_WEIGHT", Constant::Number(16.0)),
    ("HTTP2_HEADER_STATUS", Constant::Text(":status")),
    ("HTTP2_HEADER_METHOD", Constant::Text(":method")),
    ("HTTP2_HEADER_AUTHORITY", Constant::Text(":authority")),
    ("HTTP2_HEADER_SCHEME", Constant::Text(":scheme")),
    ("HTTP2_HEADER_PATH", Constant::Text(":path")),
    ("HTTP2_HEADER_PROTOCOL", Constant::Text(":protocol")),
    (
        "HTTP2_HEADER_ACCEPT_ENCODING",
        Constant::Text("accept-encoding"),
    ),
    (
        "HTTP2_HEADER_ACCEPT_LANGUAGE",
        Constant::Text("accept-language"),
    ),
    (
        "HTTP2_HEADER_ACCEPT_RANGES",
        Constant::Text("accept-ranges"),
    ),
    ("HTTP2_HEADER_ACCEPT", Constant::Text("accept")),
    (
        "HTTP2_HEADER_ACCESS_CONTROL_ALLOW_CREDENTIALS",
        Constant::Text("access-control-allow-credentials"),
    ),
    (
        "HTTP2_HEADER_ACCESS_CONTROL_ALLOW_HEADERS",
        Constant::Text("access-control-allow-headers"),
    ),
    (
        "HTTP2_HEADER_ACCESS_CONTROL_ALLOW_METHODS",
        Constant::Text("access-control-allow-methods"),
    ),
    (
        "HTTP2_HEADER_ACCESS_CONTROL_ALLOW_ORIGIN",
        Constant::Text("access-control-allow-origin"),
    ),
    (
        "HTTP2_HEADER_ACCESS_CONTROL_EXPOSE_HEADERS",
        Constant::Text("access-control-expose-headers"),
    ),
    (
        "HTTP2_HEADER_ACCESS_CONTROL_REQUEST_HEADERS",
        Constant::Text("access-control-request-headers"),
    ),
    (
        "HTTP2_HEADER_ACCESS_CONTROL_REQUEST_METHOD",
        Constant::Text("access-control-request-method"),
    ),
    ("HTTP2_HEADER_AGE", Constant::Text("age")),
    (
        "HTTP2_HEADER_AUTHORIZATION",
        Constant::Text("authorization"),
    ),
    (
        "HTTP2_HEADER_CACHE_CONTROL",
        Constant::Text("cache-control"),
    ),
    ("HTTP2_HEADER_CONNECTION", Constant::Text("connection")),
    (
        "HTTP2_HEADER_CONTENT_DISPOSITION",
        Constant::Text("content-disposition"),
    ),
    (
        "HTTP2_HEADER_CONTENT_ENCODING",
        Constant::Text("content-encoding"),
    ),
    (
        "HTTP2_HEADER_CONTENT_LENGTH",
        Constant::Text("content-length"),
    ),
    ("HTTP2_HEADER_CONTENT_TYPE", Constant::Text("content-type")),
    ("HTTP2_HEADER_COOKIE", Constant::Text("cookie")),
    ("HTTP2_HEADER_DATE", Constant::Text("date")),
    ("HTTP2_HEADER_ETAG", Constant::Text("etag")),
    ("HTTP2_HEADER_FORWARDED", Constant::Text("forwarded")),
    ("HTTP2_HEADER_HOST", Constant::Text("host")),
    (
        "HTTP2_HEADER_IF_MODIFIED_SINCE",
        Constant::Text("if-modified-since"),
    ),
    (
        "HTTP2_HEADER_IF_NONE_MATCH",
        Constant::Text("if-none-match"),
    ),
    ("HTTP2_HEADER_IF_RANGE", Constant::Text("if-range")),
    (
        "HTTP2_HEADER_LAST_MODIFIED",
        Constant::Text("last-modified"),
    ),
    ("HTTP2_HEADER_LINK", Constant::Text("link")),
    ("HTTP2_HEADER_LOCATION", Constant::Text("location")),
    ("HTTP2_HEADER_RANGE", Constant::Text("range")),
    ("HTTP2_HEADER_REFERER", Constant::Text("referer")),
    ("HTTP2_HEADER_SERVER", Constant::Text("server")),
    ("HTTP2_HEADER_SET_COOKIE", Constant::Text("set-cookie")),
    (
        "HTTP2_HEADER_STRICT_TRANSPORT_SECURITY",
        Constant::Text("strict-transport-security"),
    ),
    (
        "HTTP2_HEADER_TRANSFER_ENCODING",
        Constant::Text("transfer-encoding"),
    ),
    ("HTTP2_HEADER_TE", Constant::Text("te")),
    (
        "HTTP2_HEADER_UPGRADE_INSECURE_REQUESTS",
        Constant::Text("upgrade-insecure-requests"),
    ),
    ("HTTP2_HEADER_UPGRADE", Constant::Text("upgrade")),
    ("HTTP2_HEADER_USER_AGENT", Constant::Text("user-agent")),
    ("HTTP2_HEADER_VARY", Constant::Text("vary")),
    (
        "HTTP2_HEADER_X_CONTENT_TYPE_OPTIONS",
        Constant::Text("x-content-type-options"),
    ),
    (
        "HTTP2_HEADER_X_FRAME_OPTIONS",
        Constant::Text("x-frame-options"),
    ),
    ("HTTP2_HEADER_KEEP_ALIVE", Constant::Text("keep-alive")),
    (
        "HTTP2_HEADER_PROXY_CONNECTION",
        Constant::Text("proxy-connection"),
    ),
    (
        "HTTP2_HEADER_X_XSS_PROTECTION",
        Constant::Text("x-xss-protection"),
    ),
    ("HTTP2_HEADER_ALT_SVC", Constant::Text("alt-svc")),
    (
        "HTTP2_HEADER_CONTENT_SECURITY_POLICY",
        Constant::Text("content-security-policy"),
    ),
    ("HTTP2_HEADER_EARLY_DATA", Constant::Text("early-data")),
    ("HTTP2_HEADER_EXPECT_CT", Constant::Text("expect-ct")),
    ("HTTP2_HEADER_ORIGIN", Constant::Text("origin")),
    ("HTTP2_HEADER_PURPOSE", Constant::Text("purpose")),
    (
        "HTTP2_HEADER_TIMING_ALLOW_ORIGIN",
        Constant::Text("timing-allow-origin"),
    ),
    (
        "HTTP2_HEADER_X_FORWARDED_FOR",
        Constant::Text("x-forwarded-for"),
    ),
    ("HTTP2_HEADER_PRIORITY", Constant::Text("priority")),
    (
        "HTTP2_HEADER_ACCEPT_CHARSET",
        Constant::Text("accept-charset"),
    ),
    (
        "HTTP2_HEADER_ACCESS_CONTROL_MAX_AGE",
        Constant::Text("access-control-max-age"),
    ),
    ("HTTP2_HEADER_ALLOW", Constant::Text("allow")),
    (
        "HTTP2_HEADER_CONTENT_LANGUAGE",
        Constant::Text("content-language"),
    ),
    (
        "HTTP2_HEADER_CONTENT_LOCATION",
        Constant::Text("content-location"),
    ),
    ("HTTP2_HEADER_CONTENT_MD5", Constant::Text("content-md5")),
    (
        "HTTP2_HEADER_CONTENT_RANGE",
        Constant::Text("content-range"),
    ),
    ("HTTP2_HEADER_DNT", Constant::Text("dnt")),
    ("HTTP2_HEADER_EXPECT", Constant::Text("expect")),
    ("HTTP2_HEADER_EXPIRES", Constant::Text("expires")),
    ("HTTP2_HEADER_FROM", Constant::Text("from")),
    ("HTTP2_HEADER_IF_MATCH", Constant::Text("if-match")),
    (
        "HTTP2_HEADER_IF_UNMODIFIED_SINCE",
        Constant::Text("if-unmodified-since"),
    ),
    ("HTTP2_HEADER_MAX_FORWARDS", Constant::Text("max-forwards")),
    ("HTTP2_HEADER_PREFER", Constant::Text("prefer")),
    (
        "HTTP2_HEADER_PROXY_AUTHENTICATE",
        Constant::Text("proxy-authenticate"),
    ),
    (
        "HTTP2_HEADER_PROXY_AUTHORIZATION",
        Constant::Text("proxy-authorization"),
    ),
    ("HTTP2_HEADER_REFRESH", Constant::Text("refresh")),
    ("HTTP2_HEADER_RETRY_AFTER", Constant::Text("retry-after")),
    ("HTTP2_HEADER_TRAILER", Constant::Text("trailer")),
    ("HTTP2_HEADER_TK", Constant::Text("tk")),
    ("HTTP2_HEADER_VIA", Constant::Text("via")),
    ("HTTP2_HEADER_WARNING", Constant::Text("warning")),
    (
        "HTTP2_HEADER_WWW_AUTHENTICATE",
        Constant::Text("www-authenticate"),
    ),
    (
        "HTTP2_HEADER_HTTP2_SETTINGS",
        Constant::Text("http2-settings"),
    ),
    ("HTTP2_METHOD_ACL", Constant::Text("ACL")),
    (
        "HTTP2_METHOD_BASELINE_CONTROL",
        Constant::Text("BASELINE-CONTROL"),
    ),
    ("HTTP2_METHOD_BIND", Constant::Text("BIND")),
    ("HTTP2_METHOD_CHECKIN", Constant::Text("CHECKIN")),
    ("HTTP2_METHOD_CHECKOUT", Constant::Text("CHECKOUT")),
    ("HTTP2_METHOD_CONNECT", Constant::Text("CONNECT")),
    ("HTTP2_METHOD_COPY", Constant::Text("COPY")),
    ("HTTP2_METHOD_DELETE", Constant::Text("DELETE")),
    ("HTTP2_METHOD_GET", Constant::Text("GET")),
    ("HTTP2_METHOD_HEAD", Constant::Text("HEAD")),
    ("HTTP2_METHOD_LABEL", Constant::Text("LABEL")),
    ("HTTP2_METHOD_LINK", Constant::Text("LINK")),
    ("HTTP2_METHOD_LOCK", Constant::Text("LOCK")),
    ("HTTP2_METHOD_MERGE", Constant::Text("MERGE")),
    ("HTTP2_METHOD_MKACTIVITY", Constant::Text("MKACTIVITY")),
    ("HTTP2_METHOD_MKCALENDAR", Constant::Text("MKCALENDAR")),
    ("HTTP2_METHOD_MKCOL", Constant::Text("MKCOL")),
    (
        "HTTP2_METHOD_MKREDIRECTREF",
        Constant::Text("MKREDIRECTREF"),
    ),
    ("HTTP2_METHOD_MKWORKSPACE", Constant::Text("MKWORKSPACE")),
    ("HTTP2_METHOD_MOVE", Constant::Text("MOVE")),
    ("HTTP2_METHOD_OPTIONS", Constant::Text("OPTIONS")),
    ("HTTP2_METHOD_ORDERPATCH", Constant::Text("ORDERPATCH")),
    ("HTTP2_METHOD_PATCH", Constant::Text("PATCH")),
    ("HTTP2_METHOD_POST", Constant::Text("POST")),
    ("HTTP2_METHOD_PRI", Constant::Text("PRI")),
    ("HTTP2_METHOD_PROPFIND", Constant::Text("PROPFIND")),
    ("HTTP2_METHOD_PROPPATCH", Constant::Text("PROPPATCH")),
    ("HTTP2_METHOD_PUT", Constant::Text("PUT")),
    ("HTTP2_METHOD_REBIND", Constant::Text("REBIND")),
    ("HTTP2_METHOD_REPORT", Constant::Text("REPORT")),
    ("HTTP2_METHOD_SEARCH", Constant::Text("SEARCH")),
    ("HTTP2_METHOD_TRACE", Constant::Text("TRACE")),
    ("HTTP2_METHOD_UNBIND", Constant::Text("UNBIND")),
    ("HTTP2_METHOD_UNCHECKOUT", Constant::Text("UNCHECKOUT")),
    ("HTTP2_METHOD_UNLINK", Constant::Text("UNLINK")),
    ("HTTP2_METHOD_UNLOCK", Constant::Text("UNLOCK")),
    ("HTTP2_METHOD_UPDATE", Constant::Text("UPDATE")),
    (
        "HTTP2_METHOD_UPDATEREDIRECTREF",
        Constant::Text("UPDATEREDIRECTREF"),
    ),
    (
        "HTTP2_METHOD_VERSION_CONTROL",
        Constant::Text("VERSION-CONTROL"),
    ),
    ("HTTP_STATUS_CONTINUE", Constant::Number(100.0)),
    ("HTTP_STATUS_SWITCHING_PROTOCOLS", Constant::Number(101.0)),
    ("HTTP_STATUS_PROCESSING", Constant::Number(102.0)),
    ("HTTP_STATUS_EARLY_HINTS", Constant::Number(103.0)),
    ("HTTP_STATUS_OK", Constant::Number(200.0)),
    ("HTTP_STATUS_CREATED", Constant::Number(201.0)),
    ("HTTP_STATUS_ACCEPTED", Constant::Number(202.0)),
    (
        "HTTP_STATUS_NON_AUTHORITATIVE_INFORMATION",
        Constant::Number(203.0),
    ),
    ("HTTP_STATUS_NO_CONTENT", Constant::Number(204.0)),
    ("HTTP_STATUS_RESET_CONTENT", Constant::Number(205.0)),
    ("HTTP_STATUS_PARTIAL_CONTENT", Constant::Number(206.0)),
    ("HTTP_STATUS_MULTI_STATUS", Constant::Number(207.0)),
    ("HTTP_STATUS_ALREADY_REPORTED", Constant::Number(208.0)),
    ("HTTP_STATUS_IM_USED", Constant::Number(226.0)),
    ("HTTP_STATUS_MULTIPLE_CHOICES", Constant::Number(300.0)),
    ("HTTP_STATUS_MOVED_PERMANENTLY", Constant::Number(301.0)),
    ("HTTP_STATUS_FOUND", Constant::Number(302.0)),
    ("HTTP_STATUS_SEE_OTHER", Constant::Number(303.0)),
    ("HTTP_STATUS_NOT_MODIFIED", Constant::Number(304.0)),
    ("HTTP_STATUS_USE_PROXY", Constant::Number(305.0)),
    ("HTTP_STATUS_TEMPORARY_REDIRECT", Constant::Number(307.0)),
    ("HTTP_STATUS_PERMANENT_REDIRECT", Constant::Number(308.0)),
    ("HTTP_STATUS_BAD_REQUEST", Constant::Number(400.0)),
    ("HTTP_STATUS_UNAUTHORIZED", Constant::Number(401.0)),
    ("HTTP_STATUS_PAYMENT_REQUIRED", Constant::Number(402.0)),
    ("HTTP_STATUS_FORBIDDEN", Constant::Number(403.0)),
    ("HTTP_STATUS_NOT_FOUND", Constant::Number(404.0)),
    ("HTTP_STATUS_METHOD_NOT_ALLOWED", Constant::Number(405.0)),
    ("HTTP_STATUS_NOT_ACCEPTABLE", Constant::Number(406.0)),
    (
        "HTTP_STATUS_PROXY_AUTHENTICATION_REQUIRED",
        Constant::Number(407.0),
    ),
    ("HTTP_STATUS_REQUEST_TIMEOUT", Constant::Number(408.0)),
    ("HTTP_STATUS_CONFLICT", Constant::Number(409.0)),
    ("HTTP_STATUS_GONE", Constant::Number(410.0)),
    ("HTTP_STATUS_LENGTH_REQUIRED", Constant::Number(411.0)),
    ("HTTP_STATUS_PRECONDITION_FAILED", Constant::Number(412.0)),
    ("HTTP_STATUS_PAYLOAD_TOO_LARGE", Constant::Number(413.0)),
    ("HTTP_STATUS_URI_TOO_LONG", Constant::Number(414.0)),
    (
        "HTTP_STATUS_UNSUPPORTED_MEDIA_TYPE",
        Constant::Number(415.0),
    ),
    ("HTTP_STATUS_RANGE_NOT_SATISFIABLE", Constant::Number(416.0)),
    ("HTTP_STATUS_EXPECTATION_FAILED", Constant::Number(417.0)),
    ("HTTP_STATUS_TEAPOT", Constant::Number(418.0)),
    ("HTTP_STATUS_MISDIRECTED_REQUEST", Constant::Number(421.0)),
    ("HTTP_STATUS_UNPROCESSABLE_ENTITY", Constant::Number(422.0)),
    ("HTTP_STATUS_LOCKED", Constant::Number(423.0)),
    ("HTTP_STATUS_FAILED_DEPENDENCY", Constant::Number(424.0)),
    ("HTTP_STATUS_TOO_EARLY", Constant::Number(425.0)),
    ("HTTP_STATUS_UPGRADE_REQUIRED", Constant::Number(426.0)),
    ("HTTP_STATUS_PRECONDITION_REQUIRED", Constant::Number(428.0)),
    ("HTTP_STATUS_TOO_MANY_REQUESTS", Constant::Number(429.0)),
    (
        "HTTP_STATUS_REQUEST_HEADER_FIELDS_TOO_LARGE",
        Constant::Number(431.0),
    ),
    (
        "HTTP_STATUS_UNAVAILABLE_FOR_LEGAL_REASONS",
        Constant::Number(451.0),
    ),
    ("HTTP_STATUS_INTERNAL_SERVER_ERROR", Constant::Number(500.0)),
    ("HTTP_STATUS_NOT_IMPLEMENTED", Constant::Number(501.0)),
    ("HTTP_STATUS_BAD_GATEWAY", Constant::Number(502.0)),
    ("HTTP_STATUS_SERVICE_UNAVAILABLE", Constant::Number(503.0)),
    ("HTTP_STATUS_GATEWAY_TIMEOUT", Constant::Number(504.0)),
    (
        "HTTP_STATUS_HTTP_VERSION_NOT_SUPPORTED",
        Constant::Number(505.0),
    ),
    (
        "HTTP_STATUS_VARIANT_ALSO_NEGOTIATES",
        Constant::Number(506.0),
    ),
    ("HTTP_STATUS_INSUFFICIENT_STORAGE", Constant::Number(507.0)),
    ("HTTP_STATUS_LOOP_DETECTED", Constant::Number(508.0)),
    (
        "HTTP_STATUS_BANDWIDTH_LIMIT_EXCEEDED",
        Constant::Number(509.0),
    ),
    ("HTTP_STATUS_NOT_EXTENDED", Constant::Number(510.0)),
    (
        "HTTP_STATUS_NETWORK_AUTHENTICATION_REQUIRED",
        Constant::Number(511.0),
    ),
];
