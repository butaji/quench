//! c-ares status codes: the `Status` enum, Node's error code strings and `ares_strerror`
//! messages, and the status a DNS response code reports.

use super::super::wire::Response;

/// c-ares status codes (`ares.h`); the discriminant is the code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub(crate) enum Status {
    NoData = 1,
    FormErr,
    ServFail,
    NotFound,
    NotImp,
    Refused,
    BadQuery,
    BadName,
    BadFamily,
    BadResp,
    ConnRefused,
    Timeout,
    Eof,
    File,
    NoMem,
    Destruction,
    BadStr,
    BadFlags,
    NoName,
    BadHints,
    NotInitialized,
    LoadIphlpapi,
    AddrGetNetworkParams,
    Cancelled,
    Service,
    NoServer,
}

/// Per status, in code order: Node's error code (`ToErrorCodeString`) and `ares_strerror`.
const STATUSES: [(Status, Option<&str>, &str); 26] = [
    (
        Status::NoData,
        Some("ENODATA"),
        "DNS server returned answer with no data",
    ),
    (
        Status::FormErr,
        Some("EFORMERR"),
        "DNS server claims query was misformatted",
    ),
    (
        Status::ServFail,
        Some("ESERVFAIL"),
        "DNS server returned general failure",
    ),
    (Status::NotFound, Some("ENOTFOUND"), "Domain name not found"),
    (
        Status::NotImp,
        Some("ENOTIMP"),
        "DNS server does not implement requested operation",
    ),
    (
        Status::Refused,
        Some("EREFUSED"),
        "DNS server refused query",
    ),
    (
        Status::BadQuery,
        Some("EBADQUERY"),
        "Misformatted DNS query",
    ),
    (
        Status::BadName,
        Some("EBADNAME"),
        "Misformatted domain name",
    ),
    (
        Status::BadFamily,
        Some("EBADFAMILY"),
        "Unsupported address family",
    ),
    (Status::BadResp, Some("EBADRESP"), "Misformatted DNS reply"),
    (
        Status::ConnRefused,
        Some("ECONNREFUSED"),
        "Could not contact DNS servers",
    ),
    (
        Status::Timeout,
        Some("ETIMEOUT"),
        "Timeout while contacting DNS servers",
    ),
    (Status::Eof, Some("EOF"), "End of file"),
    (Status::File, Some("EFILE"), "Error reading file"),
    (Status::NoMem, Some("ENOMEM"), "Out of memory"),
    (
        Status::Destruction,
        Some("EDESTRUCTION"),
        "Channel is being destroyed",
    ),
    (Status::BadStr, Some("EBADSTR"), "Misformatted string"),
    (
        Status::BadFlags,
        Some("EBADFLAGS"),
        "Illegal flags specified",
    ),
    (
        Status::NoName,
        Some("ENONAME"),
        "Given hostname is not numeric",
    ),
    (
        Status::BadHints,
        Some("EBADHINTS"),
        "Illegal hints flags specified",
    ),
    (
        Status::NotInitialized,
        Some("ENOTINITIALIZED"),
        "c-ares library initialization not yet performed",
    ),
    (
        Status::LoadIphlpapi,
        Some("ELOADIPHLPAPI"),
        "Error loading iphlpapi.dll",
    ),
    (
        Status::AddrGetNetworkParams,
        Some("EADDRGETNETWORKPARAMS"),
        "Could not find GetNetworkParams function",
    ),
    (Status::Cancelled, Some("ECANCELLED"), "DNS query cancelled"),
    (Status::Service, None, "Invalid service name or number"),
    (Status::NoServer, None, "No DNS servers were configured"),
];
const SUCCESS_MESSAGE: &str = "Successful completion";
const UNKNOWN_MESSAGE: &str = "unknown";
const UNKNOWN_CODE: &str = "UNKNOWN_ARES_ERROR";
/// Node's own `setServers` status while queries are pending (src/cares_wrap.h).
pub(crate) const SET_SERVERS_PENDING: i32 = -1000;
const SET_SERVERS_PENDING_MESSAGE: &str = "There are pending queries.";

impl Status {
    fn row(self) -> &'static (Status, Option<&'static str>, &'static str) {
        &STATUSES[self as usize - 1]
    }

    /// Node's error code string for a failed query.
    pub(crate) fn code(self) -> &'static str {
        self.row().1.unwrap_or(UNKNOWN_CODE)
    }

    /// The c-ares status a DNS response code reports (`ares_dns_query_reply_tostatus`).
    pub(crate) fn of_response(response: &Response) -> Option<Self> {
        use super::super::wire::ResponseCode;
        match response.code {
            ResponseCode::NoError if response.answers.is_empty() => Some(Self::NoData),
            ResponseCode::NoError | ResponseCode::Other(_) => None,
            ResponseCode::FormErr => Some(Self::FormErr),
            ResponseCode::ServFail => Some(Self::ServFail),
            ResponseCode::NxDomain => Some(Self::NotFound),
            ResponseCode::NotImp => Some(Self::NotImp),
            ResponseCode::Refused => Some(Self::Refused),
        }
    }
}

/// `cares_wrap.strerror(code)`.
pub(crate) fn strerror(code: i32) -> &'static str {
    match code {
        0 => SUCCESS_MESSAGE,
        SET_SERVERS_PENDING => SET_SERVERS_PENDING_MESSAGE,
        _ => STATUSES
            .iter()
            .find(|row| row.0 as i32 == code)
            .map_or(UNKNOWN_MESSAGE, |row| row.2),
    }
}
