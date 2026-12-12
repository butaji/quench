//! The constant tables of the `dns` surface: Resolver options, families, orders, query
//! methods and error codes, and the argument slots of the entry points.

/// Node's `IANA_DNS_PORT`: a server on it is listed without its port.
pub(super) const IANA_DNS_PORT: f64 = 53.0;
/// A Resolver option, as `new ChannelWrap(timeout, tries, maxTimeout)` takes it in order:
/// its default and the integer bounds its validator (`validateInt32`/`validateUint32`)
/// checks.
pub(super) struct ChannelOption {
    pub(super) name: &'static str,
    pub(super) default: f64,
    pub(super) minimum: f64,
    pub(super) maximum: f64,
}

pub(super) const MAX_INT32: f64 = i32::MAX as f64;
pub(super) const CHANNEL_OPTIONS: [ChannelOption; 3] = [
    ChannelOption {
        name: "timeout",
        default: -1.0,
        minimum: -1.0,
        maximum: MAX_INT32,
    },
    ChannelOption {
        name: "tries",
        default: 4.0,
        minimum: 1.0,
        maximum: MAX_INT32,
    },
    ChannelOption {
        name: "maxTimeout",
        default: 0.0,
        minimum: 0.0,
        maximum: u32::MAX as f64,
    },
];
/// The address families `lookup` accepts.
pub(super) const FAMILIES: [f64; 3] = [0.0, 4.0, 6.0];
pub(super) const IPV6: f64 = 6.0;
pub(super) const IPV4: f64 = 4.0;
/// libuv's EAI_NODATA and EAI_NONAME, which Node reports as ENOTFOUND.
pub(super) const UV_EAI_NODATA: f64 = -3007.0;
pub(super) const UV_EAI_NONAME: f64 = -3008.0;

/// The result orders, by their option spelling and `cares_wrap` constant.
pub(super) const ORDERS: [(&str, &str); 3] = [
    ("verbatim", "DNS_ORDER_VERBATIM"),
    ("ipv4first", "DNS_ORDER_IPV4_FIRST"),
    ("ipv6first", "DNS_ORDER_IPV6_FIRST"),
];
pub(super) const ORDER_LIST: &str = "'verbatim', 'ipv4first', 'ipv6first'";
pub(super) const FAMILY_LIST: &str = "0, 4, 6";

/// Resolver methods: the public name and the `ChannelWrap` query it issues, in Node's order.
pub(super) const QUERIES: [(&str, &str, &str); 14] = [
    ("resolveAny", "queryAny", "ANY"),
    ("resolve4", "queryA", "A"),
    ("resolve6", "queryAaaa", "AAAA"),
    ("resolveCaa", "queryCaa", "CAA"),
    ("resolveCname", "queryCname", "CNAME"),
    ("resolveMx", "queryMx", "MX"),
    ("resolveNs", "queryNs", "NS"),
    ("resolveTlsa", "queryTlsa", "TLSA"),
    ("resolveTxt", "queryTxt", "TXT"),
    ("resolveSrv", "querySrv", "SRV"),
    ("resolvePtr", "queryPtr", "PTR"),
    ("resolveNaptr", "queryNaptr", "NAPTR"),
    ("resolveSoa", "querySoa", "SOA"),
    ("reverse", "getHostByAddr", ""),
];

/// The module-level names bound to the default resolver, in export order.
pub(super) const DEFAULT_RESOLVER_METHODS: [&str; 16] = [
    "getServers",
    "resolve",
    "resolve4",
    "resolve6",
    "resolveAny",
    "resolveCaa",
    "resolveCname",
    "resolveMx",
    "resolveNaptr",
    "resolveNs",
    "resolvePtr",
    "resolveSoa",
    "resolveSrv",
    "resolveTlsa",
    "resolveTxt",
    "reverse",
];

/// c-ares' error codes, exported as `dns.NODATA = 'ENODATA'` and so on.
pub(super) const ERROR_CODES: [&str; 24] = [
    "NODATA",
    "FORMERR",
    "SERVFAIL",
    "NOTFOUND",
    "NOTIMP",
    "REFUSED",
    "BADQUERY",
    "BADNAME",
    "BADFAMILY",
    "BADRESP",
    "CONNREFUSED",
    "TIMEOUT",
    "EOF",
    "FILE",
    "NOMEM",
    "DESTRUCTION",
    "BADSTR",
    "BADFLAGS",
    "NONAME",
    "BADHINTS",
    "NOTINITIALIZED",
    "LOADIPHLPAPI",
    "ADDRGETNETWORKPARAMS",
    "CANCELLED",
];

/// The third positional argument: a callback where the entry point takes one, and the
/// `ttls` or `service` the completion receives.
pub(super) use crate::modules::js::THIRD_ARGUMENT as THIRD_ARG;
/// `lookupService(address, port)`: the arguments a promise call needs; a callback adds one.
pub(super) const SERVICE_LOOKUP_ARGS: usize = 2;
