//! The `ANY` projection: every other projection's entries, in Node's order.

use super::super::wire::{RecordData, RecordType, Response};
use super::fields::{Item, Reply, list, number, property, text};
use super::hostent::{Family, host};
use super::records::{caa, mx, names, naptr, soa_object, srv, tlsa, txt};
use super::status::Status;

/// `AnyTraits::Parse`: every projection in Node's order, each tolerating ENODATA.
pub(super) fn any(response: &Response) -> Result<Reply, Status> {
    let mut items: Vec<Option<Item>> = Vec::new();
    any_hosts(response, &mut items)?;
    mx(response, &mut items);
    typed_names(response, RecordType::Ns, "NS", &mut items)?;
    txt(response, true, &mut items);
    srv(response, &mut items);
    typed_names(response, RecordType::Ptr, "PTR", &mut items)?;
    naptr(response, true, &mut items);
    if let Some(RecordData::Soa(soa)) = response
        .answers
        .iter()
        .find(|record| record.kind == Some(RecordType::Soa))
        .map(|record| &record.data)
    {
        items.push(Some(Item::Object(soa_object(soa, true))));
    }
    tlsa(response, &mut items);
    caa(response, &mut items);
    Ok(list(items))
}

/// The A and AAAA entries; an IPv4 answer that is an alias is reported as its `CNAME`.
fn any_hosts(response: &Response, items: &mut Vec<Option<Item>>) -> Result<(), Status> {
    tolerate(host(response, Family::V4).map(|host| {
        if host.aliased {
            items.push(typed_entry(host.name, "CNAME"));
        } else {
            items.extend(
                host.addresses
                    .into_iter()
                    .map(|entry| address_entry(entry, "A")),
            );
        }
    }))?;
    tolerate(host(response, Family::V6).map(|host| {
        items.extend(
            host.addresses
                .into_iter()
                .map(|entry| address_entry(entry, "AAAA")),
        );
    }))
}

/// The entries of `kind`'s names, each tagged with `kind_label`.
fn typed_names(
    response: &Response,
    kind: RecordType,
    kind_label: &str,
    items: &mut Vec<Option<Item>>,
) -> Result<(), Status> {
    tolerate(names(response, kind).map(|names| {
        items.extend(names.into_iter().map(|name| typed_entry(name, kind_label)));
    }))
}

/// `{ value, type }`.
fn typed_entry(value: String, kind: &str) -> Option<Item> {
    Some(Item::Object(vec![
        property("value", text(value)),
        property("type", text(kind)),
    ]))
}

/// `{ address, ttl, type }`.
fn address_entry((address, ttl): (String, u32), kind: &str) -> Option<Item> {
    Some(Item::Object(vec![
        property("address", text(address)),
        property("ttl", number(ttl)),
        property("type", text(kind)),
    ]))
}

/// A missing record set (`ENODATA`) is not a failure of `ANY`.
fn tolerate(result: Result<(), Status>) -> Result<(), Status> {
    match result {
        Err(Status::NoData) | Ok(()) => Ok(()),
        Err(status) => Err(status),
    }
}
