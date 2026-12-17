//! Resolver outcomes with c-ares' status codes, and the per-query projection of a decoded
//! response into the values Node's `cares_wrap` hands to JavaScript (src/cares_wrap.cc
//! over c-ares 1.34's legacy reply parsers).

#[path = "answers/any.rs"]
mod any;
#[path = "answers/fields.rs"]
mod fields;
#[path = "answers/hostent.rs"]
mod hostent;
#[path = "answers/records.rs"]
mod records;
#[path = "answers/status.rs"]
mod status;

pub(crate) use fields::{Answer, Field, Item, Object, Reply};
pub(crate) use status::{SET_SERVERS_PENDING, Status, strerror};

use super::wire::{RecordType, Response};
use any::any;
use fields::{list, texts};
use hostent::{Family, addresses, host};
use records::{caa, mx, names, naptr, soa, srv, tlsa, txt};

/// The resolver queries `ChannelWrap` exposes, in Node's prototype order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QueryKind {
    Reverse,
    A,
    Any,
    Aaaa,
    Caa,
    Cname,
    Mx,
    Naptr,
    Ns,
    Ptr,
    Srv,
    Soa,
    Tlsa,
    Txt,
}

/// `ChannelWrap.prototype` query methods and the kind each sends.
pub(crate) const QUERIES: [(&str, QueryKind); 14] = [
    ("getHostByAddr", QueryKind::Reverse),
    ("queryA", QueryKind::A),
    ("queryAny", QueryKind::Any),
    ("queryAaaa", QueryKind::Aaaa),
    ("queryCaa", QueryKind::Caa),
    ("queryCname", QueryKind::Cname),
    ("queryMx", QueryKind::Mx),
    ("queryNaptr", QueryKind::Naptr),
    ("queryNs", QueryKind::Ns),
    ("queryPtr", QueryKind::Ptr),
    ("querySrv", QueryKind::Srv),
    ("querySoa", QueryKind::Soa),
    ("queryTlsa", QueryKind::Tlsa),
    ("queryTxt", QueryKind::Txt),
];

/// The record type each query kind asks for, in `QueryKind` declaration order.
const RECORD_TYPES: [RecordType; 14] = [
    RecordType::Ptr,
    RecordType::A,
    RecordType::Any,
    RecordType::Aaaa,
    RecordType::Caa,
    RecordType::Cname,
    RecordType::Mx,
    RecordType::Naptr,
    RecordType::Ns,
    RecordType::Ptr,
    RecordType::Srv,
    RecordType::Soa,
    RecordType::Tlsa,
    RecordType::Txt,
];

impl QueryKind {
    /// The record type the query asks for; a reverse lookup asks for PTR records.
    pub(crate) fn record_type(self) -> RecordType {
        RECORD_TYPES[self as usize]
    }
}

/// Project an answered query; `Err` is the status the query fails with.
pub(crate) fn project(kind: QueryKind, response: &Response) -> Result<Reply, Status> {
    match kind {
        QueryKind::A => addresses(response, Family::V4),
        QueryKind::Aaaa => addresses(response, Family::V6),
        QueryKind::Cname => host(response, Family::V4).map(|host| list(texts([host.name]))),
        QueryKind::Ns => names_reply(response, RecordType::Ns),
        QueryKind::Ptr | QueryKind::Reverse => names_reply(response, RecordType::Ptr),
        QueryKind::Soa => soa(response),
        QueryKind::Any => any(response),
        QueryKind::Caa
        | QueryKind::Mx
        | QueryKind::Naptr
        | QueryKind::Srv
        | QueryKind::Tlsa
        | QueryKind::Txt => Ok(list(record_items(kind, response))),
    }
}

fn names_reply(response: &Response, kind: RecordType) -> Result<Reply, Status> {
    names(response, kind).map(|names| list(texts(names)))
}

/// The entries of the record-list projections that read answers directly. `Caa` is the one
/// left once `project` has routed the other kinds.
fn record_items(kind: QueryKind, response: &Response) -> Vec<Option<Item>> {
    let mut items = Vec::new();
    match kind {
        QueryKind::Mx => mx(response, &mut items),
        QueryKind::Txt => txt(response, false, &mut items),
        QueryKind::Srv => srv(response, &mut items),
        QueryKind::Naptr => naptr(response, false, &mut items),
        QueryKind::Tlsa => tlsa(response, &mut items),
        QueryKind::Reverse
        | QueryKind::A
        | QueryKind::Any
        | QueryKind::Aaaa
        | QueryKind::Caa
        | QueryKind::Cname
        | QueryKind::Ns
        | QueryKind::Ptr
        | QueryKind::Soa => caa(response, &mut items),
    }
    items
}
