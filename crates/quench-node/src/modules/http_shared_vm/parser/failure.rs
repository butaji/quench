//! llhttp's failure names and reasons: each failure is an (error name, reason) pair.

pub(super) type Failure = (&'static str, &'static str);
pub(super) const INVALID_METHOD: Failure = ("HPE_INVALID_METHOD", "Invalid method encountered");
pub(super) const INVALID_CONSTANT: Failure = ("HPE_INVALID_CONSTANT", "Expected HTTP/");
pub(super) const INVALID_VERSION: Failure = ("HPE_INVALID_VERSION", "Invalid HTTP version");
pub(super) const INVALID_STATUS: Failure = ("HPE_INVALID_STATUS", "Invalid status code");
pub(super) const INVALID_URL: Failure = ("HPE_INVALID_URL", "Invalid char in url path");
pub(super) const INVALID_HEADER_TOKEN: Failure =
    ("HPE_INVALID_HEADER_TOKEN", "Invalid header token");
pub(super) const INVALID_HEADER_VALUE: Failure =
    ("HPE_INVALID_HEADER_TOKEN", "Invalid header value char");
pub(super) const LF_EXPECTED: Failure =
    ("HPE_LF_EXPECTED", "Missing expected LF after header value");
pub(super) const HEADER_OVERFLOW: Failure = ("HPE_HEADER_OVERFLOW", "Header overflow");
pub(super) const INVALID_CONTENT_LENGTH: Failure = (
    "HPE_INVALID_CONTENT_LENGTH",
    "Invalid character in Content-Length",
);
pub(super) const DUPLICATE_CONTENT_LENGTH: Failure =
    ("HPE_UNEXPECTED_CONTENT_LENGTH", "Duplicate Content-Length");
pub(super) const TRANSFER_ENCODING_WITH_LENGTH: Failure = (
    "HPE_INVALID_TRANSFER_ENCODING",
    "Transfer-Encoding can't be present with Content-Length",
);
pub(super) const INVALID_TRANSFER_ENCODING: Failure = (
    "HPE_INVALID_TRANSFER_ENCODING",
    "Request has invalid `Transfer-Encoding`",
);
pub(super) const INVALID_CHUNK_SIZE: Failure =
    ("HPE_INVALID_CHUNK_SIZE", "Invalid character in chunk size");
pub(super) const CHUNK_DATA_END: Failure = ("HPE_STRICT", "Expected LF after chunk data");
pub(super) const INVALID_EOF: Failure = ("HPE_INVALID_EOF_STATE", "Invalid EOF state");
