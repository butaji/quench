//! The `blob:nodedata:` object URL registry: a `Map` from each URL id to its handle entry,
//! kept in the binding's private data object.

use super::{data, BLOB_SCHEME, ENTRY_ARGUMENTS, NODE_DATA};
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::define_data;
use crate::modules::js::{arg, get, Context};
use quench_runtime::{RootId, RootedError};

/// The `Map` of object URLs to their handles, with the map's own methods kept for the binding.
pub(super) fn define_object_url_store(
    c: &mut Context<'_>,
    data: RootId,
) -> Result<(), RootedError> {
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
