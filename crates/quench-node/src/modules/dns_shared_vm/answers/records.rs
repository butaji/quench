//! The record-list projections: each DNS record type's answer entries, and the SOA object.

use super::super::wire::{RecordData, RecordType, Response, Soa};
use super::fields::{number, property, records_in, text, Answer, Field, Item, Object, Reply};
use super::status::Status;
use crate::modules::buffer_codec::latin1_text;

/// The names of `kind` records; a set with none is `ENODATA`.
pub(super) fn names(response: &Response, kind: RecordType) -> Result<Vec<String>, Status> {
    let names: Vec<String> = records_in(response, kind, false)
        .filter_map(|data| match data {
            RecordData::Name(name) => Some(name.clone()),
            RecordData::A(..)
            | RecordData::Aaaa(..)
            | RecordData::Soa(..)
            | RecordData::Mx { .. }
            | RecordData::Txt(..)
            | RecordData::Srv { .. }
            | RecordData::Naptr { .. }
            | RecordData::Tlsa { .. }
            | RecordData::Caa { .. }
            | RecordData::Other => None,
        })
        .collect();
    if names.is_empty() {
        Err(Status::NoData)
    } else {
        Ok(names)
    }
}

pub(super) fn mx(response: &Response, items: &mut Vec<Option<Item>>) {
    for data in records_in(response, RecordType::Mx, false) {
        if let RecordData::Mx { priority, exchange } = data {
            items.push(Some(Item::Object(vec![
                property("exchange", text(exchange.clone())),
                property("priority", number(*priority)),
                property("type", text("MX")),
            ])));
        }
    }
}

pub(super) fn txt(response: &Response, typed: bool, items: &mut Vec<Option<Item>>) {
    for data in records_in(response, RecordType::Txt, true) {
        let RecordData::Txt(strings) = data else {
            continue;
        };
        if strings.is_empty() {
            continue;
        }
        let entries = strings.iter().map(|string| latin1_text(string)).collect();
        items.push(Some(if typed {
            Item::Object(vec![
                property("entries", Field::Strings(entries)),
                property("type", text("TXT")),
            ])
        } else {
            Item::Strings(entries)
        }));
    }
}

pub(super) fn srv(response: &Response, items: &mut Vec<Option<Item>>) {
    for data in records_in(response, RecordType::Srv, false) {
        if let RecordData::Srv {
            priority,
            weight,
            port,
            target,
        } = data
        {
            items.push(Some(Item::Object(vec![
                property("name", text(target.clone())),
                property("port", number(*port)),
                property("priority", number(*priority)),
                property("weight", number(*weight)),
                property("type", text("SRV")),
            ])));
        }
    }
}

pub(super) fn naptr(response: &Response, typed: bool, items: &mut Vec<Option<Item>>) {
    for data in records_in(response, RecordType::Naptr, false) {
        if let RecordData::Naptr {
            order,
            preference,
            flags,
            service,
            regexp,
            replacement,
        } = data
        {
            items.push(Some(Item::Object(vec![
                property("flags", text(latin1_text(flags))),
                property("service", text(latin1_text(service))),
                property("regexp", text(latin1_text(regexp))),
                property("replacement", text(replacement.clone())),
                property("order", number(*order)),
                property("preference", number(*preference)),
                property(
                    "type",
                    if typed {
                        text("NAPTR")
                    } else {
                        Field::Undefined
                    },
                ),
            ])));
        }
    }
}

pub(super) fn soa_object(soa: &Soa, typed: bool) -> Object {
    vec![
        property("nsname", text(soa.nsname.clone())),
        property("hostmaster", text(soa.hostmaster.clone())),
        property("serial", number(soa.serial)),
        property("refresh", number(soa.refresh)),
        property("retry", number(soa.retry)),
        property("expire", number(soa.expire)),
        property("minttl", number(soa.minttl)),
        property("type", if typed { text("SOA") } else { Field::Undefined }),
    ]
}

/// The SOA projection: the first SOA record as an object, else `BADRESP`.
pub(super) fn soa(response: &Response) -> Result<Reply, Status> {
    records_in(response, RecordType::Soa, false)
        .find_map(|data| match data {
            RecordData::Soa(soa) => Some(Reply {
                answer: Answer::Object(soa_object(soa, false)),
                ttls: None,
            }),
            RecordData::A(..)
            | RecordData::Aaaa(..)
            | RecordData::Name(..)
            | RecordData::Mx { .. }
            | RecordData::Txt(..)
            | RecordData::Srv { .. }
            | RecordData::Naptr { .. }
            | RecordData::Tlsa { .. }
            | RecordData::Caa { .. }
            | RecordData::Other => None,
        })
        .ok_or(Status::BadResp)
}

/// TLSA records keep their answer index: other records leave holes.
pub(super) fn tlsa(response: &Response, items: &mut Vec<Option<Item>>) {
    let offset = items.len();
    for (index, record) in response.answers.iter().enumerate() {
        let RecordData::Tlsa {
            usage,
            selector,
            matching,
            data,
        } = &record.data
        else {
            continue;
        };
        if data.is_empty() {
            continue;
        }
        if items.len() <= offset + index {
            items.resize(offset + index + 1, None);
        }
        items[offset + index] = Some(Item::Object(vec![
            property("certUsage", number(*usage)),
            property("selector", number(*selector)),
            property("match", number(*matching)),
            property("data", Field::ArrayBuffer(data.clone())),
        ]));
    }
}

pub(super) fn caa(response: &Response, items: &mut Vec<Option<Item>>) {
    for data in records_in(response, RecordType::Caa, true) {
        if let RecordData::Caa { flags, tag, value } = data {
            items.push(Some(Item::Object(vec![
                property("critical", number(*flags)),
                property("type", text("CAA")),
                (latin1_text(tag), text(latin1_text(value))),
            ])));
        }
    }
}
