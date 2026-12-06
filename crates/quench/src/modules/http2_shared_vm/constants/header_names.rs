//! The `HTTP2_HEADER_*` names of `http2.constants`.

use super::Constant;

pub(super) const TABLE: &[(&str, Constant)] = &[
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
];
