//! `Blob` and `File` (`lib/internal/blob.js`, `lib/internal/file.js`), and the object
//! URLs `URL.createObjectURL` registers and `buffer.resolveObjectURL` resolves.
//!
//! A Blob's slots are its binding handle (`internalBinding('blob')`), size and type; the
//! handle's parts own the bytes, so slices share them.

use crate::modules::blob_binding_shared_vm as binding;
use crate::modules::event_target_shared_vm::{
    Attrs, DataValue, Key, Member as TableMember, install_members,
};
use crate::modules::js::{Context, Outcome, THIRD_ARGUMENT, arg, call_method, get, is_nullish, is_undefined, put};
use crate::modules::webstreams_shared_vm::{
    self as web, Brand, ClassMember, WebError, custom_inspect, deferred, install, literal, record,
    rejected_with, throw,
};
use crate::{
    modules::host_members::{captured, current, function, members},
    modules::js::node_state,
};
use quench_runtime::units::HEX_DIGITS_PER_BYTE;
use quench_runtime::{RootId, RootedError};

/// The declared parameter count of the `File` constructor `(fileBits, fileName, options)`.
const FILE_LENGTH: u32 = 2;
/// The declared parameter count of a `[util.inspect.custom]` method `(depth, options)`.
pub(crate) const INSPECT_CUSTOM_LENGTH: u32 = 2;

members!(
    Member,
    "blobMembers",
    BlobRoute,
    {
        Construction(ConstructionMember) [BlobConstruct, FileConstruct],
        Blob(BlobMember) [Size, Type, Slice, ArrayBuffer, Text, Bytes, Stream],
        File(FileMember) [BlobInspect, FileInspect, Name, LastModified],
        Stream(StreamMember) [
            ReadStep,
            TextDecode,
            BytesView,
            StreamStart,
            StreamPull,
            StreamCancel,
            StreamStep,
        ],
        ObjectUrl(ObjectUrlMember) [CreateObjectUrl, RevokeObjectUrl, ResolveObjectUrl],
    }
);

/// The `builtin_cache` key of the realm's `[Blob, File]`.
const CLASSES: &str = "\0blob:classes";
/// The interfaces' names, also their `Symbol.toStringTag`s.
const BLOB: &str = "Blob";
const FILE: &str = "File";

/// A Blob's slots.
mod field {
    pub(crate) use crate::modules::keys::HANDLE;
    pub(crate) use crate::modules::keys::TYPE;
    pub(super) use quench_runtime::property_names::LENGTH;
    pub(super) const FILE: &str = "file";
    pub(crate) use crate::modules::keys::NAME;
    pub(super) const LAST_MODIFIED: &str = "lastModified";
    pub(crate) use crate::modules::keys::CHUNKS;
    pub(crate) use crate::modules::keys::CONTROLLER;
    pub(crate) use crate::modules::keys::NEXT;
    pub(super) const PENDING: &str = "pendingPulls";
}
use field::*;

#[path = "blob_shared_vm/construction.rs"]
mod construction;
#[path = "blob_shared_vm/member_bodies.rs"]
mod member_bodies;
#[path = "blob_shared_vm/object_urls.rs"]
mod object_urls;
#[path = "blob_shared_vm/reads.rs"]
mod reads;
use construction::*;
pub(crate) use member_bodies::member;
pub(crate) use object_urls::*;
use reads::*;

/// The `endings` values Blob accepts.
const TRANSPARENT: &str = "transparent";
const NATIVE: &str = "native";
/// The platform's line ending, which `endings: 'native'` writes.
#[cfg(windows)]
const EOL: &str = "\r\n";
#[cfg(not(windows))]
const EOL: &str = "\n";
/// The printable ASCII range a MIME type may use (`disallowedTypeCharacters`).
const TYPE_CHARACTERS: std::ops::RangeInclusive<u16> = 0x20..=0x7E;
/// A UUID's bytes, version nibble and RFC 4122 variant bits.
pub(crate) const UUID_BYTES: usize = 16;
pub(crate) const UUID_VERSION_BYTE: usize = 6;
pub(crate) const UUID_VARIANT_BYTE: usize = 8;
pub(crate) const UUID_VERSION_4: u8 = 0x40;
const UUID_VERSION_MASK: u8 = 0x0F;
pub(crate) const UUID_VARIANT_RFC4122: u8 = 0x80;
const UUID_VARIANT_MASK: u8 = 0x3F;
pub(crate) const UUID_GROUP_ENDS: [usize; 4] = [4, 6, 8, 10];

const BLOB_MEMBERS: [ClassMember<Member>; 7] = [
    ClassMember::Getter("type", Member::Type),
    ClassMember::Getter("size", Member::Size),
    ClassMember::Method("slice", Member::Slice, 0),
    ClassMember::Method("arrayBuffer", Member::ArrayBuffer, 0),
    ClassMember::Method("text", Member::Text, 0),
    ClassMember::Method("bytes", Member::Bytes, 0),
    ClassMember::Method("stream", Member::Stream, 0),
];

const FILE_MEMBERS: [ClassMember<Member>; 2] = [
    ClassMember::Getter("name", Member::Name),
    ClassMember::Getter("lastModified", Member::LastModified),
];

/// `[Blob, File]`, built once.
pub(crate) fn classes(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    let cached = node_state(c)
        .borrow()
        .apis
        .builtin_cache
        .get(CLASSES)
        .copied();
    let table = match cached {
        Some(table) => table,
        None => {
            let table = c.with_startup_intrinsics(build)?;
            let retained = c.retain(table)?;
            node_state(c)
                .borrow_mut()
                .apis
                .builtin_cache
                .insert(CLASSES.to_owned(), retained);
            table
        }
    };
    Ok((get(c, table, BLOB)?, get(c, table, FILE)?))
}

fn build(c: &mut Context<'_>) -> Outcome {
    let table = record(c, &[], &[])?;
    let blob = class(c, Member::BlobConstruct, BLOB, 0, Member::BlobInspect)?;
    let prototype = get(c, blob, "prototype")?;
    install(c, prototype, &BLOB_MEMBERS)?;
    let file = class(c, Member::FileConstruct, FILE, FILE_LENGTH, Member::FileInspect)?;
    let file_prototype = get(c, file, "prototype")?;
    install(c, file_prototype, &FILE_MEMBERS)?;
    c.set_prototype_rooted(file_prototype, prototype)?;
    c.set_prototype_rooted(file, blob)?;
    put(c, table, BLOB, blob)?;
    put(c, table, FILE, file)?;
    Ok(table)
}

fn class(c: &mut Context<'_>, member: Member, name: &str, length: u32, inspect: Member) -> Outcome {
    let constructor = crate::modules::host_members::constructor(c, member, name)?;
    web::set_length(c, constructor, length)?;
    let prototype = get(c, constructor, "prototype")?;
    install_members(
        c,
        constructor,
        &[TableMember::Data(Key::Name("prototype"), DataValue::Capture(0))],
        Attrs::of(&[]),
        &[prototype],
    )?;
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let tag = get(c, symbol, "toStringTag")?;
    let value = c.string_rooted(name);
    install_members(
        c,
        prototype,
        &[TableMember::Data(Key::Rooted(tag), DataValue::Capture(0))],
        Attrs::CONFIGURABLE,
        &[value],
    )?;
    let registry = get(c, symbol, "for")?;
    let description = c.string_rooted("nodejs.util.inspect.custom");
    let key = c.call_rooted(registry, symbol, &[description])?;
    let function = web::method_function(
        c,
        inspect,
        "[nodejs.util.inspect.custom]",
        INSPECT_CUSTOM_LENGTH,
    )?;
    install_members(
        c,
        prototype,
        &[TableMember::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[function],
    )?;
    Ok(constructor)
}

use crate::modules::keys::SLOT;

fn slot(c: &mut Context<'_>, value: RootId) -> Result<Option<RootId>, RootedError> {
    crate::modules::private_slots::read(c, value, SLOT)
}

pub(crate) fn is_blob(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    Ok(slot(c, value)?.is_some())
}

fn this_blob(c: &mut Context<'_>, this: RootId) -> Outcome {
    match slot(c, this)? {
        Some(state) => Ok(state),
        None => Err(throw(c, WebError::InvalidThis(BLOB))),
    }
}

/// A MIME type as Blob keeps it: lowercase, or empty when it has non-printable characters.
fn normalize_type(c: &mut Context<'_>, value: RootId) -> Outcome {
    let units = c.to_string_code_units(value)?;
    if units.iter().any(|unit| !TYPE_CHARACTERS.contains(unit)) {
        return Ok(c.string_rooted(""));
    }
    Ok(c.string_rooted(&String::from_utf16_lossy(&units).to_ascii_lowercase()))
}

/// The Blob slots over `handle`.
fn blob_record(c: &mut Context<'_>, handle: RootId, length: f64, kind: RootId) -> Outcome {
    let length = c.number(length);
    record(c, &[HANDLE, LENGTH, TYPE], &[handle, length, kind])
}

/// `createBlob(handle, length, type)`: a new Blob over `handle`.
pub(crate) fn from_handle(
    c: &mut Context<'_>,
    handle: RootId,
    length: f64,
    kind: RootId,
) -> Outcome {
    let (blob, _) = classes(c)?;
    let prototype = get(c, blob, "prototype")?;
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    let state = blob_record(c, handle, length, kind)?;
    crate::modules::private_slots::write(c, object, SLOT, state)?;
    Ok(object)
}

/// A Blob of `bytes` with `type`.
pub(crate) fn from_bytes(c: &mut Context<'_>, bytes: Vec<u8>, kind: &str) -> Outcome {
    let length = bytes.len() as f64;
    let view = c.uint8_array_from_rooted(bytes)?;
    let handle = binding::create_handle(c, &[view])?;
    let kind = c.string_rooted(kind);
    from_handle(c, handle, length, kind)
}

/// The bytes of a Blob's parts, in order.
pub(crate) fn chunks(c: &mut Context<'_>, blob: RootId) -> Result<Vec<Vec<u8>>, RootedError> {
    let state = slot(c, blob)?.ok_or_else(|| RootedError::host("Blob expected"))?;
    let handle = get(c, state, HANDLE)?;
    binding::handle_chunks(c, handle)
}

/// A Blob's `type`.
pub(crate) fn type_of(c: &mut Context<'_>, blob: RootId) -> Result<String, RootedError> {
    let state = slot(c, blob)?.ok_or_else(|| RootedError::host("Blob expected"))?;
    let kind = get(c, state, TYPE)?;
    c.to_string(kind)
}

/// `getSource(source, endings)`: the source as handle-ready bytes or a Blob's handle.
fn source(c: &mut Context<'_>, source: RootId, native: bool) -> Result<(f64, RootId), RootedError> {
    if let Some(state) = slot(c, source)? {
        let length = web::num(c, state, LENGTH)?;
        return Ok((length, get(c, state, HANDLE)?));
    }
    let bytes = if c
        .has_builtin_brand_rooted(source, quench_runtime::BuiltinBrand::AnyArrayBuffer)?
        || c.has_builtin_brand_rooted(source, quench_runtime::BuiltinBrand::ArrayBufferView)?
    {
        let parts = web::view_parts(c, source)?;
        match parts {
            Some(parts) => c
                .with_buffer_bytes_rooted(parts.buffer, |bytes| {
                    bytes[parts.offset..parts.offset + parts.length].to_vec()
                })
                .unwrap_or_default(),
            None => c
                .with_buffer_bytes_rooted(source, <[u8]>::to_vec)
                .unwrap_or_default(),
        }
    } else {
        let units = c.to_string_code_units(source)?;
        let mut text = String::from_utf16_lossy(&units);
        if native {
            text = text.replace("\r\n", "\n").replace('\n', EOL);
        }
        text.into_bytes()
    };
    let length = bytes.len() as f64;
    Ok((length, c.uint8_array_from_rooted(bytes)?))
}

/// A slice bound as `Blob.prototype.slice` clamps it: relative to the end when negative.
fn clamp(
    c: &mut Context<'_>,
    value: RootId,
    length: f64,
    default: f64,
) -> Result<f64, RootedError> {
    let number = if is_undefined(c, value) {
        default
    } else {
        c.to_number(value)?
    };
    let clamped = if number < 0.0 {
        (length + number).max(0.0)
    } else {
        number.min(length)
    };
    Ok(if clamped.is_nan() {
        0.0
    } else {
        clamped.trunc()
    })
}

fn slice(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let state = this_blob(c, this)?;
    let length = web::num(c, state, LENGTH)?;
    let (start, end, kind) = (arg(c, args, 0), arg(c, args, 1), arg(c, args, THIRD_ARGUMENT));
    let start = clamp(c, start, length, 0.0)?;
    let end = clamp(c, end, length, length)?;
    let kind = if is_undefined(c, kind) {
        c.string_rooted("")
    } else {
        kind
    };
    let kind = normalize_type(c, kind)?;
    let span = (end - start).max(0.0);
    let handle = get(c, state, HANDLE)?;
    let sliced = binding::slice_handle(c, handle, start as usize, (start + span) as usize)?;
    from_handle(c, sliced, span, kind)
}

fn inspect_blob(c: &mut Context<'_>, this: RootId, args: &[RootId], file: bool) -> Outcome {
    let state = this_blob(c, this)?;
    let size = get(c, state, LENGTH)?;
    let kind = get(c, state, TYPE)?;
    let data = if file {
        let name = get(c, state, NAME)?;
        let modified = get(c, state, LAST_MODIFIED)?;
        literal(
            c,
            &["size", "type", "name", "lastModified"],
            &[size, kind, name, modified],
        )?
    } else {
        literal(c, &["size", "type"], &[size, kind])?
    };
    custom_inspect(c, this, if file { FILE } else { BLOB }, data, args)
}

fn file_state(c: &mut Context<'_>, this: RootId) -> Outcome {
    match slot(c, this)? {
        Some(state) if web::flag(c, state, field::FILE)? => Ok(state),
        _ => Err(throw(c, WebError::InvalidThis(FILE))),
    }
}

/// A fresh `blob:nodedata:` id: an RFC 4122 version 4 UUID.
fn random_uuid() -> String {
    let mut bytes = [0u8; UUID_BYTES];
    fill_random(&mut bytes);
    uuid_v4_text(bytes)
}

/// The text of the version 4 UUID that `bytes` (random) makes: its version and variant bits set,
/// grouped as RFC 4122 writes it.
pub(crate) fn uuid_v4_text(mut bytes: [u8; UUID_BYTES]) -> String {
    bytes[UUID_VERSION_BYTE] = (bytes[UUID_VERSION_BYTE] & UUID_VERSION_MASK) | UUID_VERSION_4;
    bytes[UUID_VARIANT_BYTE] =
        (bytes[UUID_VARIANT_BYTE] & UUID_VARIANT_MASK) | UUID_VARIANT_RFC4122;
    let mut text = String::with_capacity(UUID_BYTES * HEX_DIGITS_PER_BYTE + UUID_GROUP_ENDS.len());
    for (index, byte) in bytes.iter().enumerate() {
        if UUID_GROUP_ENDS.contains(&index) {
            text.push('-');
        }
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

/// A FormData entry's File for the Blob `value`: the File itself when no `filename` is
/// given, else a File over the same bytes named `filename` (or `blob` for a plain Blob).
pub(crate) fn as_file(c: &mut Context<'_>, value: RootId, filename: Option<RootId>) -> Outcome {
    let state = slot(c, value)?.ok_or_else(|| RootedError::host("Blob expected"))?;
    let is_file = web::flag(c, state, field::FILE)?;
    if is_file && filename.is_none() {
        return Ok(value);
    }
    let name = match filename {
        Some(name) => {
            let units = c.to_string_code_units(name)?;
            c.string_rooted(&String::from_utf16_lossy(&units))
        }
        None => c.string_rooted("blob"),
    };
    let modified = if is_file {
        get(c, state, LAST_MODIFIED)?
    } else {
        c.number(now())
    };
    let handle = get(c, state, HANDLE)?;
    let length = web::num(c, state, LENGTH)?;
    let kind = get(c, state, TYPE)?;
    let file = from_handle(c, handle, length, kind)?;
    let (_, file_class) = classes(c)?;
    let prototype = get(c, file_class, "prototype")?;
    c.set_prototype_rooted(file, prototype)?;
    let copy = slot(c, file)?.ok_or_else(|| RootedError::host("File lost its slots"))?;
    put(c, copy, NAME, name)?;
    put(c, copy, LAST_MODIFIED, modified)?;
    web::put_flag(c, copy, field::FILE, true)?;
    Ok(file)
}

/// `Date.now()`.
fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|time| time.as_millis() as f64)
        .unwrap_or(0.0)
}

/// `structuredClone(blob)`: a Blob over the same immutable handle, or `None` for any
/// other value.
pub(crate) fn clone(c: &mut Context<'_>, value: RootId) -> Result<Option<RootId>, RootedError> {
    let Some(state) = slot(c, value)? else {
        return Ok(None);
    };
    let handle = get(c, state, HANDLE)?;
    let length = web::num(c, state, LENGTH)?;
    let kind = get(c, state, TYPE)?;
    let blob = from_handle(c, handle, length, kind)?;
    if web::flag(c, state, field::FILE)? {
        let (_, file) = classes(c)?;
        let prototype = get(c, file, "prototype")?;
        c.set_prototype_rooted(blob, prototype)?;
        let copy = slot(c, blob)?.ok_or_else(|| RootedError::host("cloned Blob lost its slots"))?;
        for name in [NAME, LAST_MODIFIED] {
            let value = get(c, state, name)?;
            put(c, copy, name, value)?;
        }
        web::put_flag(c, copy, field::FILE, true)?;
    }
    Ok(Some(blob))
}

/// The lazy `Blob` and `File` globals' initializer.
pub(crate) fn initialize_globals(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let (blob, file) = classes(c)?;
    let global = c.global_root()?;
    let members = [
        TableMember::Data(Key::Name(BLOB), DataValue::Capture(0)),
        TableMember::Data(Key::Name(FILE), DataValue::Capture(1)),
    ];
    install_members(c, global, &members, Attrs::HIDDEN, &[blob, file])?;
    Ok(c.undefined())
}

/// The globals `initialize_globals` defines.
pub(crate) const GLOBALS: [&str; 2] = [BLOB, FILE];
