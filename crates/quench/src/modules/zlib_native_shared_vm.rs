//! `internalBinding('zlib')` (src/node_zlib.cc): compression handles lib/zlib.js drives.
#[path = "zlib_native_shared_vm/binding_objects.rs"]
mod binding_objects;
#[path = "zlib_native_shared_vm/init.rs"]
mod init;
#[path = "zlib_native_shared_vm/transfer.rs"]
mod transfer;

pub(crate) use init::initialize;
pub(crate) use transfer::{poll, write, write_sync};

use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::zlib_constants::Mode;
use super::zlib_native_codec::{Codec as Engine, Failure};
use crate::host::NodeHost;
use crate::modules::js::weak_position;
use crate::modules::js::{Context, get, node_state, remove_dead};
use quench_runtime::{HostWeakRoot, RootId, RootedError, Runtime};
use std::sync::mpsc::Receiver;
const CACHE: &str = "\0binding:zlib/native";
#[derive(Default)]
pub(crate) struct State {
    entries: Vec<Entry>,
}
struct Entry {
    identity: HostWeakRoot,
    mode: Mode,
    phase: Phase,
    closing: Closing,
}

/// Whether a close arrived while the handle was busy; it then runs once the handle is ready.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Closing {
    #[default]
    Open,
    Requested,
}
enum Phase {
    New,
    Ready(Engine),
    Busy(Receiver<transfer::Completed>),
}
fn fail(c: &mut Context<'_>, message: &str) -> RootedError {
    match c.type_error_rooted(message) {
        Ok(e) => c.throw(e),
        Err(e) => e,
    }
}
fn number(c: &mut Context<'_>, args: &[RootId], index: usize) -> Result<usize, RootedError> {
    let v = args
        .get(index)
        .copied()
        .ok_or_else(|| RootedError::host("compression argument missing"))?;
    let n = c.to_number(v)?;
    if n.is_finite() && n >= 0.0 && n.fract() == 0.0 && n <= usize::MAX as f64 {
        Ok(n as usize)
    } else {
        Err(fail(c, "Invalid compression buffer range"))
    }
}
fn find_index(c: &mut Context<'_>, handle: RootId) -> Result<Option<usize>, RootedError> {
    let shared = node_state(c);
    let keys = shared
        .borrow()
        .native
        .zlib
        .entries
        .iter()
        .map(|e| e.identity)
        .collect::<Vec<_>>();
    weak_position(c, keys, handle)
}
fn index(c: &mut Context<'_>, handle: RootId) -> Result<usize, RootedError> {
    find_index(c, handle)?.ok_or_else(|| fail(c, "Invalid or closed compression handle"))
}

fn payload(c: &mut Context<'_>, api: RootId, handle: RootId) -> Result<RootId, RootedError> {
    let map = get(c, api, "handles")?;
    c.weak_map_get_rooted(map, handle)
}
pub(crate) fn binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let shared = node_state(c);
    if let Some(v) = shared.borrow().apis.builtin_cache.get(CACHE).copied() {
        return Ok(v);
    }
    let binding = c.with_startup_intrinsics(binding_objects::build)?;
    let root = c.retain(binding)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(CACHE.into(), root);
    Ok(binding)
}
pub(crate) fn create(
    c: &mut Context<'_>,
    handle: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("compression mode missing"))?;
    let value = c.to_number(value)?;
    let mode = Mode::ZLIB
        .into_iter()
        .find(|mode| *mode as i32 as f64 == value)
        .ok_or_else(|| fail(c, "Invalid zlib mode"))?;
    create_handle(c, handle, mode)
}
pub(crate) fn create_brotli_encoder(
    c: &mut Context<'_>,
    handle: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    create_handle(c, handle, Mode::BrotliCompress)
}
pub(crate) fn create_brotli_decoder(
    c: &mut Context<'_>,
    handle: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    create_handle(c, handle, Mode::BrotliDecompress)
}
pub(crate) fn create_zstd_compress(
    c: &mut Context<'_>,
    handle: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    create_handle(c, handle, Mode::ZstdCompress)
}
pub(crate) fn create_zstd_decompress(
    c: &mut Context<'_>,
    handle: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    create_handle(c, handle, Mode::ZstdDecompress)
}
fn create_handle(c: &mut Context<'_>, handle: RootId, mode: Mode) -> Result<RootId, RootedError> {
    let api = c.host_function_data()?;
    let data = c.null_object_rooted()?;
    let map = get(c, api, "handles")?;
    let set = get(c, api, "set")?;
    c.call_rooted(set, map, &[handle, data])?;
    let identity = c.host_weak_root(handle)?;
    node_state(c).borrow_mut().native.zlib.entries.push(Entry {
        identity,
        mode,
        phase: Phase::New,
        closing: Closing::Open,
    });
    Ok(handle)
}
fn close_handle(c: &mut Context<'_>, api: RootId, handle: RootId) -> Result<(), RootedError> {
    let data = payload(c, api, handle)?;
    if !c.is_object_rooted(data)? {
        return Err(fail(c, "Invalid compression handle"));
    }
    let Some(i) = find_index(c, handle)? else {
        return Ok(());
    };
    let shared = node_state(c);
    if matches!(shared.borrow().native.zlib.entries[i].phase, Phase::Busy(_)) {
        shared.borrow_mut().native.zlib.entries[i].closing = Closing::Requested;
        return Ok(());
    }
    let entry = shared.borrow_mut().native.zlib.entries.remove(i);
    c.release_host_weak_root(entry.identity);
    let undefined = c.undefined();
    install_members(
        c,
        data,
        &[Member::Data(Key::Name("state"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[undefined],
    )?;
    install_members(
        c,
        data,
        &[Member::Data(Key::Name("callback"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[undefined],
    )?;
    Ok(())
}
pub(crate) fn close(
    c: &mut Context<'_>,
    handle: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let api = c.host_function_data()?;
    close_handle(c, api, handle)?;
    Ok(c.undefined())
}
/// Report a codec failure through the handle's `onerror`, as `EmitError` does; like
/// `MakeCallback`, a handle without one (still initializing) reports nothing.
fn emit_error(c: &mut Context<'_>, handle: RootId, error: &Failure) -> Result<(), RootedError> {
    let callback = get(c, handle, "onerror")?;
    if !c.is_callable_rooted(callback)? {
        return Ok(());
    }
    let message = c.string_rooted(&error.message);
    let errno = c.number(error.errno as f64);
    let code = c.string_rooted(error.code.as_str());
    c.call_rooted(callback, handle, &[message, errno, code])?;
    Ok(())
}
/// Run `operation` on a ready engine; a busy engine is a write in progress.
fn with_engine(
    c: &mut Context<'_>,
    handle: RootId,
    busy: &str,
    operation: impl FnOnce(&mut Engine) -> Result<(), Failure>,
) -> Result<RootId, RootedError> {
    let i = index(c, handle)?;
    let shared = node_state(c);
    let result = match &mut shared.borrow_mut().native.zlib.entries[i].phase {
        Phase::Ready(engine) => Some(operation(engine)),
        Phase::Busy(_) => None,
        Phase::New => Some(Ok(())),
    };
    match result {
        None => {
            let error = c.error_rooted(busy)?;
            Err(c.throw(error))
        }
        Some(Err(error)) => {
            emit_error(c, handle, &error)?;
            Ok(c.undefined())
        }
        Some(Ok(())) => Ok(c.undefined()),
    }
}
/// `reset()`.
pub(crate) fn reset(
    c: &mut Context<'_>,
    handle: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    with_engine(
        c,
        handle,
        "Cannot reset zlib stream while a write is in progress",
        Engine::reset,
    )
}
/// `params(level, strategy)` takes two arguments.
const PARAMS_ARGUMENT_COUNT: usize = 2;
/// `params(level, strategy)`.
pub(crate) fn params(
    c: &mut Context<'_>,
    handle: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let mut values = [0; PARAMS_ARGUMENT_COUNT];
    for (value, arg) in values.iter_mut().zip(args) {
        *value = c.to_number(*arg)? as i32;
    }
    let [level, strategy] = values;
    with_engine(
        c,
        handle,
        "Cannot set parameters while a write is in progress",
        |engine| engine.params(level, strategy),
    )
}
/// `crc32(data, value)`: zlib's CRC-32 continued from `value` over a view or a string's
/// UTF-8 bytes.
pub(crate) fn crc32(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("crc32 data missing"))?;
    let bytes = match c.string_text(data)? {
        Some(text) => text.into_bytes(),
        None => c
            .view_bytes_rooted(data)
            .ok_or_else(|| fail(c, "crc32 data must be a string or a buffer view"))?,
    };
    let value = match args.get(1) {
        Some(value) => c.to_number(*value)? as u32,
        None => 0,
    };
    let crc = bytes
        .chunks(libz_rs_sys::uInt::MAX as usize)
        .fold(value, |crc, chunk| {
            // SAFETY: a valid buffer of the length passed.
            unsafe {
                libz_rs_sys::crc32(crc.into(), chunk.as_ptr(), chunk.len() as libz_rs_sys::uInt)
                    as u32
            }
        });
    Ok(c.number(f64::from(crc)))
}
pub(crate) fn prune(runtime: &mut Runtime<NodeHost>) {
    let shared = runtime.host_mut().shared_state();
    let dead = remove_dead(&mut shared.borrow_mut().native.zlib.entries, |e| {
        runtime.host_weak_root_is_live(e.identity)
    });
    for entry in dead {
        runtime.release_host_weak_root(entry.identity);
    }
}
pub(crate) fn cleanup(runtime: &mut Runtime<NodeHost>) {
    let shared = runtime.host_mut().shared_state();
    let entries = std::mem::take(&mut shared.borrow_mut().native.zlib.entries);
    for entry in entries {
        runtime.release_host_weak_root(entry.identity);
    }
}

crate::host::startup_snapshot::snap_empty!(State { entries } "a zlib stream");
