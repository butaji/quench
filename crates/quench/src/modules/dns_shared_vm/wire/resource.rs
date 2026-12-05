//! The resource records of a response: each record's header and its type-specific data.

use super::*;

/// The record that starts at the reader's offset.
pub(super) fn record(reader: &mut Reader<'_>) -> Result<Record, BadResponse> {
    reader.name()?;
    let kind = RecordType::from_number(reader.u16()?);
    let class = reader.u16()?;
    let ttl = reader.u32()?;
    let length = usize::from(reader.u16()?);
    let end = reader.offset + length;
    if end > reader.message.len() {
        return Err(BadResponse);
    }
    let data = record_data(reader, kind, end, length)?;
    if reader.offset != end {
        return Err(BadResponse);
    }
    Ok(Record {
        kind,
        class,
        ttl,
        data,
    })
}

/// The data of a record of `kind`, whose `length` bytes end at `end`.
fn record_data(
    reader: &mut Reader<'_>,
    kind: Option<RecordType>,
    end: usize,
    length: usize,
) -> Result<RecordData, BadResponse> {
    Ok(match kind {
        Some(RecordType::A) => {
            RecordData::A(reader.take(IPV4_LEN)?.try_into().map_err(|_| BadResponse)?)
        }
        Some(RecordType::Aaaa) => {
            RecordData::Aaaa(reader.take(IPV6_LEN)?.try_into().map_err(|_| BadResponse)?)
        }
        Some(RecordType::Ns | RecordType::Cname | RecordType::Ptr) => {
            RecordData::Name(reader.name()?)
        }
        Some(RecordType::Soa) => soa_data(reader)?,
        Some(RecordType::Mx) => RecordData::Mx {
            priority: reader.u16()?,
            exchange: reader.name()?,
        },
        Some(RecordType::Txt) => txt_data(reader, end)?,
        Some(RecordType::Srv) => RecordData::Srv {
            priority: reader.u16()?,
            weight: reader.u16()?,
            port: reader.u16()?,
            target: reader.name()?,
        },
        _ => payload_data(reader, kind, end, length)?,
    })
}

/// The data of a record with a structured payload (`NAPTR`, `TLSA`, `CAA`), or of one kept as
/// bytes (`ANY` and unknown types).
fn payload_data(
    reader: &mut Reader<'_>,
    kind: Option<RecordType>,
    end: usize,
    length: usize,
) -> Result<RecordData, BadResponse> {
    Ok(match kind {
        Some(RecordType::Naptr) => naptr_data(reader)?,
        Some(RecordType::Tlsa) => tlsa_data(reader, end)?,
        Some(RecordType::Caa) => caa_data(reader, end)?,
        _ => {
            reader.take(length)?;
            RecordData::Other
        }
    })
}

fn soa_data(reader: &mut Reader<'_>) -> Result<RecordData, BadResponse> {
    Ok(RecordData::Soa(Soa {
        nsname: reader.name()?,
        hostmaster: reader.name()?,
        serial: reader.u32()?,
        refresh: reader.u32()?,
        retry: reader.u32()?,
        expire: reader.u32()?,
        minttl: reader.u32()?,
    }))
}

fn txt_data(reader: &mut Reader<'_>, end: usize) -> Result<RecordData, BadResponse> {
    let mut strings = Vec::new();
    while reader.offset < end {
        strings.push(reader.character_string()?);
    }
    Ok(RecordData::Txt(strings))
}

fn naptr_data(reader: &mut Reader<'_>) -> Result<RecordData, BadResponse> {
    Ok(RecordData::Naptr {
        order: reader.u16()?,
        preference: reader.u16()?,
        flags: reader.character_string()?,
        service: reader.character_string()?,
        regexp: reader.character_string()?,
        replacement: reader.name()?,
    })
}

fn tlsa_data(reader: &mut Reader<'_>, end: usize) -> Result<RecordData, BadResponse> {
    Ok(RecordData::Tlsa {
        usage: reader.u8()?,
        selector: reader.u8()?,
        matching: reader.u8()?,
        data: reader
            .take(end.checked_sub(reader.offset).ok_or(BadResponse)?)?
            .to_vec(),
    })
}

fn caa_data(reader: &mut Reader<'_>, end: usize) -> Result<RecordData, BadResponse> {
    let flags = reader.u8()?;
    let tag = reader.character_string()?;
    let value = reader
        .take(end.checked_sub(reader.offset).ok_or(BadResponse)?)?
        .to_vec();
    Ok(RecordData::Caa { flags, tag, value })
}
