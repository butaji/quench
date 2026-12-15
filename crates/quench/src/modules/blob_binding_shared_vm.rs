//! `internalBinding('blob')` (src/node_blob.cc): the byte handles behind Node's
//! lib/internal/blob.js and the `blob:nodedata:` object URL registry.
//!
//! A handle holds its parts (buffers and the ranges they cover) under a private symbol,
//! so slices share bytes and the collector owns their lifetime. Every part of a
//! Quench Blob is memory-resident, so a reader answers each pull synchronously.
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::event_target_shared_vm::{
    Attrs, Key, Member, MethodData, install_members,
};
use crate::modules::host_members::define_data;
use crate::modules::js::{Context, arg, get, node_state};
use quench_runtime::{BuiltinBrand, RootId, RootedError};

/// `bob::Status` values a reader reports to its pull callback.
/// The `[handle, length, type]` arguments of `storeDataObject`.
const ENTRY_ARGUMENTS: std::ops::Range<usize> = 1..4;
const STATUS_EOS: f64 = 0.0;
const STATUS_CONTINUE: f64 = 1.0;
/// The scheme and opaque-path base of the URLs `URL.createObjectURL` makes.
const BLOB_SCHEME: &str = "blob";
const NODE_DATA: &str = "nodedata";

/// The slots of the binding's private data.
mod data {
    pub(super) const HANDLE_PROTOTYPE: &str = "0";
    pub(super) const READER_PROTOTYPE: &str = "1";
    pub(super) const STORE: &str = "2";
    pub(super) const BYTES: &str = "3";
    pub(super) const MAP_GET: &str = "4";
    pub(super) const MAP_SET: &str = "5";
    pub(super) const MAP_DELETE: &str = "6";
}

/// A handle's private state is its list of parts, each `[buffer, start, end]` (one per
/// source, as a DataQueue keeps its entries); a reader's adds the next part to deliver.
mod state {
    pub(super) const PARTS: &str = "0";
    pub(super) const NEXT: &str = "1";
    pub(super) const BUFFER: &str = "0";
    pub(super) const START: &str = "1";
    pub(super) const END: &str = "2";
}

const NATIVES: &[(&'static str, MarkedOperation)] = &[
    ("createBlob", marked_operation!("blobBindingCreate")),
    (
        "storeDataObject",
        marked_operation!("blobBindingStoreDataObject"),
    ),
    (
        "getDataObject",
        marked_operation!("blobBindingGetDataObject"),
    ),
    (
        "revokeObjectURL",
        marked_operation!("blobBindingRevokeObjectUrl"),
    ),
    ("concat", marked_operation!("blobBindingConcat")),
    (
        "createBlobFromFilePath",
        marked_operation!("blobBindingCreateFromFilePath"),
    ),
];

/// The `builtin_cache` key of the binding's private data.
const DATA: &str = "\0binding:blob:data";

/// A handle or reader prototype with `methods`.
fn native_prototype(
    c: &mut Context<'_>,
    methods: &[(&'static str, MarkedOperation)],
    data: RootId,
) -> Result<RootId, RootedError> {
    let prototype = c.object_rooted()?;
    let members: Vec<Member> = methods
        .iter()
        .map(|&(method, operation)| Member::method(method, operation, MethodData::Capture(0)))
        .collect();
    install_members(c, prototype, &members, Attrs::HIDDEN, &[data])?;
    Ok(prototype)
}

pub(crate) fn binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0binding:blob", |c| {
        c.with_startup_intrinsics(|c| {
            let data = c.array_rooted(&[])?;
            define_binding_data(c, data)?;
            let retained = c.retain(data)?;
            node_state(c)
                .borrow_mut()
                .apis
                .builtin_cache
                .insert(DATA.to_owned(), retained);
            let binding = c.object_rooted()?;
            let members: Vec<Member> = NATIVES
                .iter()
                .map(|&(name, operation)| Member::method(name, operation, MethodData::Capture(0)))
                .collect();
            install_members(c, binding, &members, Attrs::ENUMERABLE, &[data])?;
            Ok(binding)
        })
    })
}

/// The prototypes, the object-URL store and the bytes symbol the binding's natives read.
fn define_binding_data(c: &mut Context<'_>, data: RootId) -> Result<(), RootedError> {
    define_handle_prototypes(c, data)?;
    define_object_url_store(c, data)?;
    let bytes = c.private_symbol_rooted(Some("node:blob:bytes"));
    define_data(c, data, &[(Key::Name(data::BYTES), bytes)], Attrs::ENUMERABLE)
}

/// The handle and reader prototypes, whose methods are the blob natives.
fn define_handle_prototypes(c: &mut Context<'_>, data: RootId) -> Result<(), RootedError> {
    let handle = native_prototype(
        c,
        &[
            ("getReader", marked_operation!("blobHandleGetReader")),
            ("slice", marked_operation!("blobHandleSlice")),
        ],
        data,
    )?;
    define_data(c, data, &[(Key::Name(data::HANDLE_PROTOTYPE), handle)], Attrs::ENUMERABLE)?;
    let reader = native_prototype(
        c,
        &[
            ("pull", marked_operation!("blobReaderPull")),
            ("setWakeup", marked_operation!("blobReaderSetWakeup")),
        ],
        data,
    )?;
    define_data(c, data, &[(Key::Name(data::READER_PROTOTYPE), reader)], Attrs::ENUMERABLE)
}

/// The `Map` of object URLs to their handles, with the map's own methods kept for the binding.
fn define_object_url_store(c: &mut Context<'_>, data: RootId) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let map = get(c, global, "Map")?;
    let store = c.construct_rooted(map, map, &[])?;
    let map_prototype = get(c, map, "prototype")?;
    let mut entries = vec![(Key::Name(data::STORE), store)];
    for (slot, method) in [
        (data::MAP_GET, "get"),
        (data::MAP_SET, "set"),
        (data::MAP_DELETE, "delete"),
    ] {
        let function = get(c, map_prototype, method)?;
        entries.push((Key::Name(slot), function));
    }
    define_data(c, data, &entries, Attrs::ENUMERABLE)
}

/// The binding's private data, building the binding on first use.
fn data(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    if let Some(data) = node_state(c).borrow().apis.builtin_cache.get(DATA).copied() {
        return Ok(data);
    }
    binding(c)?;
    node_state(c)
        .borrow()
        .apis
        .builtin_cache
        .get(DATA)
        .copied()
        .ok_or_else(|| RootedError::host("blob binding data missing"))
}

fn number(c: &mut Context<'_>, value: RootId) -> Result<usize, RootedError> {
    let number = c.to_number(value)?;
    Ok(if number.is_finite() && number > 0.0 {
        number as usize
    } else {
        0
    })
}

/// A new object of `prototype` whose private state is `values`.
fn with_state(
    c: &mut Context<'_>,
    prototype_slot: &str,
    values: &[RootId],
) -> Result<RootId, RootedError> {
    let data = data(c)?;
    let prototype = get(c, data, prototype_slot)?;
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    let state = c.array_rooted(values)?;
    let key = get(c, data, data::BYTES)?;
    define_data(c, object, &[(Key::Rooted(key), state)], Attrs::of(&[]))?;
    Ok(object)
}

/// The private state of a handle or reader, or `None` for any other value.
fn state_of(c: &mut Context<'_>, object: RootId) -> Result<Option<RootId>, RootedError> {
    if !c.is_object_rooted(object)? {
        return Ok(None);
    }
    let data = data(c)?;
    let key = get(c, data, data::BYTES)?;
    let state = c.get_property_rooted(object, key)?;
    Ok(c.is_object_rooted(state)?.then_some(state))
}

/// One part: a buffer and the byte range of it the part covers.
struct Part {
    buffer: RootId,
    start: usize,
    end: usize,
}

fn length(c: &mut Context<'_>, array: RootId) -> Result<usize, RootedError> {
    let length = get(c, array, "length")?;
    number(c, length)
}

/// A handle's parts.
fn parts(c: &mut Context<'_>, state: RootId) -> Result<Vec<Part>, RootedError> {
    let list = get(c, state, state::PARTS)?;
    let count = length(c, list)?;
    let mut parts = Vec::with_capacity(count);
    for index in 0..count {
        let part = get(c, list, &index.to_string())?;
        let buffer = get(c, part, state::BUFFER)?;
        let start = get(c, part, state::START)?;
        let start = number(c, start)?;
        let end = get(c, part, state::END)?;
        let end = number(c, end)?;
        parts.push(Part { buffer, start, end });
    }
    Ok(parts)
}

/// A handle over `parts`, dropping empty ones.
fn handle(c: &mut Context<'_>, parts: &[Part]) -> Result<RootId, RootedError> {
    let mut list = Vec::with_capacity(parts.len());
    for part in parts.iter().filter(|part| part.end > part.start) {
        let start = c.number(part.start as f64);
        let end = c.number(part.end as f64);
        list.push(c.array_rooted(&[part.buffer, start, end])?);
    }
    let list = c.array_rooted(&list)?;
    with_state(c, data::HANDLE_PROTOTYPE, &[list])
}

fn part_bytes(c: &mut Context<'_>, part: &Part) -> Vec<u8> {
    c.with_buffer_bytes_rooted(part.buffer, |bytes| {
        bytes.get(part.start..part.end).unwrap_or_default().to_vec()
    })
    .unwrap_or_default()
}

/// `createBlob(sources, length)`: a handle over the sources' parts, each source a
/// Uint8Array the library copied or another handle.
pub(crate) fn create(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let sources = arg(c, args, 0);
    let sources = c.array_like_values_rooted(sources)?;
    create_handle(c, &sources)
}

/// A handle over `sources`, each a Uint8Array whose bytes the handle owns or another handle.
pub(crate) fn create_handle(
    c: &mut Context<'_>,
    sources: &[RootId],
) -> Result<RootId, RootedError> {
    let mut all = Vec::new();
    for &source in sources {
        if let Some(state) = state_of(c, source)? {
            all.extend(parts(c, state)?);
        } else if c.has_builtin_brand_rooted(source, BuiltinBrand::ArrayBufferView)? {
            let buffer = get(c, source, "buffer")?;
            let offset = get(c, source, "byteOffset")?;
            let start = number(c, offset)?;
            let size = get(c, source, "byteLength")?;
            let end = start + number(c, size)?;
            all.push(Part { buffer, start, end });
        } else {
            return Err(RootedError::host("Incorrect Blob initialization type"));
        }
    }
    handle(c, &all)
}

/// `handle.slice(start, end)`: a handle over the same bytes between those offsets.
pub(crate) fn slice(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let start = arg(c, args, 0);
    let start = number(c, start)?;
    let end = arg(c, args, 1);
    let end = number(c, end)?;
    slice_handle(c, receiver, start, end)
}

/// A handle over `handle`'s bytes from `start` to `end`.
pub(crate) fn slice_handle(
    c: &mut Context<'_>,
    source: RootId,
    start: usize,
    end: usize,
) -> Result<RootId, RootedError> {
    let state = state_of(c, source)?.ok_or_else(|| RootedError::host("Blob handle expected"))?;
    let end = end.max(start);
    let mut offset = 0;
    let mut sliced = Vec::new();
    for part in parts(c, state)? {
        let size = part.end - part.start;
        let from = start.saturating_sub(offset).min(size);
        let to = end.saturating_sub(offset).min(size);
        if to > from {
            sliced.push(Part {
                buffer: part.buffer,
                start: part.start + from,
                end: part.start + to,
            });
        }
        offset += size;
    }
    handle(c, &sliced)
}

/// The bytes of each of `handle`'s parts, in order.
pub(crate) fn handle_chunks(
    c: &mut Context<'_>,
    handle: RootId,
) -> Result<Vec<Vec<u8>>, RootedError> {
    let state = state_of(c, handle)?.ok_or_else(|| RootedError::host("Blob handle expected"))?;
    let parts = parts(c, state)?;
    Ok(parts.iter().map(|part| part_bytes(c, part)).collect())
}

/// `handle.getReader()`: a reader over this handle's parts.
pub(crate) fn get_reader(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = state_of(c, receiver)?.ok_or_else(|| RootedError::host("Blob handle expected"))?;
    let list = get(c, state, state::PARTS)?;
    let next = c.number(0.0);
    with_state(c, data::READER_PROTOTYPE, &[list, next])
}

/// `reader.pull(callback)`: the next part with STATUS_CONTINUE, then STATUS_EOS.
pub(crate) fn pull(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = state_of(c, receiver)?.ok_or_else(|| RootedError::host("Blob reader expected"))?;
    let callback = arg(c, args, 0);
    let all = parts(c, state)?;
    let next = get(c, state, state::NEXT)?;
    let next = number(c, next)?;
    let undefined = c.undefined();
    let Some(part) = all.get(next) else {
        let status = c.number(STATUS_EOS);
        c.call_rooted(callback, undefined, &[status, undefined])?;
        return Ok(status);
    };
    let following = c.number((next + 1) as f64);
    define_data(c, state, &[(Key::Name(state::NEXT), following)], Attrs::ENUMERABLE)?;
    let bytes = part_bytes(c, part);
    let view = c.uint8_array_rooted(&bytes)?;
    let buffer = get(c, view, "buffer")?;
    let status = c.number(STATUS_CONTINUE);
    c.call_rooted(callback, undefined, &[status, buffer])?;
    Ok(status)
}

/// `reader.setWakeup(fn)`: a memory-resident reader never blocks, so it never wakes.
pub(crate) fn set_wakeup(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(c.undefined())
}

/// `concat(buffers)`: one ArrayBuffer of the buffers' bytes.
pub(crate) fn concat(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let parts = arg(c, args, 0);
    let count = length(c, parts)?;
    let mut bytes = Vec::new();
    for index in 0..count {
        let part = get(c, parts, &index.to_string())?;
        if c.has_builtin_brand_rooted(part, BuiltinBrand::ArrayBufferView)?
            || c.has_builtin_brand_rooted(part, BuiltinBrand::AnyArrayBuffer)?
        {
            c.with_buffer_bytes_rooted(part, |part| bytes.extend_from_slice(part));
        }
    }
    let view = c.uint8_array_rooted(&bytes)?;
    get(c, view, "buffer")
}

fn store_call(c: &mut Context<'_>, method: &str, args: &[RootId]) -> Result<RootId, RootedError> {
    let data = data(c)?;
    let store = get(c, data, data::STORE)?;
    let function = get(c, data, method)?;
    c.call_rooted(function, store, args)
}

/// `storeDataObject(id, handle, length, type)`.
pub(crate) fn store_data_object(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = arg(c, args, 0);
    let entry = args.get(ENTRY_ARGUMENTS).unwrap_or_default();
    store(c, id, entry)?;
    Ok(c.undefined())
}

/// Registers `[handle, length, type]` under `id`.
pub(crate) fn store(c: &mut Context<'_>, id: RootId, entry: &[RootId]) -> Result<(), RootedError> {
    let entry = c.array_rooted(entry)?;
    store_call(c, data::MAP_SET, &[id, entry]).map(drop)
}

/// The `[handle, length, type]` registered under `id`, or undefined.
pub(crate) fn lookup(c: &mut Context<'_>, id: RootId) -> Result<RootId, RootedError> {
    store_call(c, data::MAP_GET, &[id])
}

/// The id a `blob:nodedata:<id>` URL names.
pub(crate) fn object_url_id(url: &str) -> Option<String> {
    let url = url::Url::parse(url)
        .ok()
        .filter(|url| url.scheme() == BLOB_SCHEME)?;
    let (base, id) = url.path().split_once(':')?;
    (base == NODE_DATA && !id.contains(':')).then(|| id.to_owned())
}

/// The URL `URL.createObjectURL` gives the object registered under `id`.
pub(crate) fn object_url(id: &str) -> String {
    format!("{BLOB_SCHEME}:{NODE_DATA}:{id}")
}

/// `getDataObject(id)`: `[handle, length, type]`, or undefined.
pub(crate) fn get_data_object(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = arg(c, args, 0);
    store_call(c, data::MAP_GET, &[id])
}

/// `revokeObjectURL(url)`: forget the object a `blob:nodedata:` URL names.
pub(crate) fn revoke_object_url(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let url = arg(c, args, 0);
    let url = c.to_string(url)?;
    if let Some(id) = object_url_id(&url) {
        let id = c.string_rooted(&id);
        store_call(c, data::MAP_DELETE, &[id])?;
    }
    Ok(c.undefined())
}

/// `createBlobFromFilePath(path)`: `[handle, length]`, or undefined when the file cannot
/// be read. The file's bytes are read when the Blob is made.
pub(crate) fn create_from_file_path(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let path = arg(c, args, 0);
    let path = c.to_string(path)?;
    let Ok(bytes) = std::fs::read(&path) else {
        return Ok(c.undefined());
    };
    let view = c.uint8_array_rooted(&bytes)?;
    let buffer = get(c, view, "buffer")?;
    let handle = handle(
        c,
        &[Part {
            buffer,
            start: 0,
            end: bytes.len(),
        }],
    )?;
    let length = c.number(bytes.len() as f64);
    c.array_rooted(&[handle, length])
}
