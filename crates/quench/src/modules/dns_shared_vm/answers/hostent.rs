//! `ares_parse_a_reply`/`ares_parse_aaaa_reply` as a hostent, and the address projections
//! built on it.

use super::super::system::ipv6_text;
use super::super::wire::{CLASS_IN, Record, RecordData, RecordType, Response};
use super::fields::{Answer, Reply, texts};
use super::status::Status;
use crate::modules::node_errors_shared_vm::ensure;
use std::net::{Ipv4Addr, Ipv6Addr};

/// The address family a hostent projection keeps.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Family {
    V4,
    V6,
}

/// CNAMEs rename the target and cap address TTLs; the name is the first CNAME target, or
/// the question when there is none.
pub(super) struct Host {
    pub(super) name: String,
    pub(super) aliased: bool,
    pub(super) addresses: Vec<(String, u32)>,
}

/// The answers of a hostent, folded one record at a time in answer order.
struct HostScan {
    first_target: Option<String>,
    cname_ttl: u32,
    nodes: Vec<(String, u32)>,
    any: bool,
}

pub(super) fn host(response: &Response, family: Family) -> Result<Host, Status> {
    let mut scan = HostScan {
        first_target: None,
        cname_ttl: u32::MAX,
        nodes: Vec::new(),
        any: false,
    };
    for record in response
        .answers
        .iter()
        .filter(|record| record.class == CLASS_IN)
    {
        scan.record(record, family);
    }
    scan.finish(response.question.clone().unwrap_or_default())
}

impl HostScan {
    fn record(&mut self, record: &Record, family: Family) {
        match &record.data {
            RecordData::Name(target) if record.kind == Some(RecordType::Cname) => {
                self.first_target.get_or_insert_with(|| target.clone());
                self.cname_ttl = self.cname_ttl.min(record.ttl);
                self.any = true;
            }
            RecordData::A(octets) => {
                self.any = true;
                if family == Family::V4 {
                    self.nodes
                        .push((Ipv4Addr::from(*octets).to_string(), record.ttl));
                }
            }
            RecordData::Aaaa(octets) => {
                self.any = true;
                if family == Family::V6 {
                    self.nodes
                        .push((ipv6_text(Ipv6Addr::from(*octets)), record.ttl));
                }
            }
            RecordData::Name(..)
            | RecordData::Soa(..)
            | RecordData::Mx { .. }
            | RecordData::Txt(..)
            | RecordData::Srv { .. }
            | RecordData::Naptr { .. }
            | RecordData::Tlsa { .. }
            | RecordData::Caa { .. }
            | RecordData::Other => {}
        }
    }

    fn finish(self, question: String) -> Result<Host, Status> {
        let aliased = self.first_target.is_some();
        ensure(!(!self.any || (self.nodes.is_empty() && !aliased)), || {
            Status::NoData
        })?;
        let cname_ttl = self.cname_ttl;
        let addresses = self
            .nodes
            .into_iter()
            .map(|(address, ttl)| (address, ttl.min(cname_ttl)))
            .collect();
        Ok(Host {
            name: self.first_target.unwrap_or(question),
            aliased,
            addresses,
        })
    }
}

/// The A or AAAA projection: the addresses with their TTLs.
pub(super) fn addresses(response: &Response, family: Family) -> Result<Reply, Status> {
    let host = host(response, family)?;
    let (addresses, ttls): (Vec<_>, Vec<_>) = host.addresses.into_iter().unzip();
    Ok(Reply {
        answer: Answer::List(texts(addresses)),
        ttls: Some(ttls),
    })
}
