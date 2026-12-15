//! `node:buffer` is Node's lib/buffer.js over `internalBinding('buffer')`; this module
//! gives host code its canonical `Buffer`, `FastBuffer` and prototype.
use crate::modules::js::{Context, get, node_state};
use crate::modules::node_errors_shared_vm::{Plain, throw_plain_coded};
use quench_runtime::{RootId, RootedError};

const FAST_BUFFER_CACHE: &str = "\0builtin:buffer/FastBuffer";
/// The cache key of `FastBuffer` itself, which shares `Buffer.prototype` and constructs
/// without `Buffer()`'s deprecation.
pub(crate) const FAST_BUFFER_CONSTRUCTOR: &str = "\0builtin:buffer/FastBufferConstructor";

/// `FastBuffer`: the class Node's own code constructs Buffers with.
pub(crate) fn fast_buffer_constructor(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    fast_buffer_class(c)?;
    let shared = node_state(c);
    let constructor = shared
        .borrow()
        .apis
        .builtin_cache
        .get(FAST_BUFFER_CONSTRUCTOR)
        .copied();
    constructor.ok_or_else(|| RootedError::host("FastBuffer is not initialized"))
}

/// `buffer.js`'s `Buffer.poolSize = 64 * 1024` and `kPoolAlignment = 64`, which the host's
/// pool follows until `buffer.js` loads (no script can change them before).
const POOL_SIZE: usize = 64 * 1024;
const POOL_ALIGNMENT: usize = 64;
/// `internal/buffer.js`'s `alignmentPadding(alignment)`: a multiple of 8, at least 8.
const MIN_ALIGNMENT_PADDING: usize = 8;
/// `createUnsafeBuffer` keeps a buffer this small on the heap instead of a backing store.
const HEAP_BUFFER_LIMIT: usize = 64;
/// `alignPool` keeps pooled slices 8-byte aligned.
const POOL_SLICE_ALIGNMENT: usize = 8;

/// Who owns Buffer's allocation pool: nobody yet, the host (which allocated before
/// `buffer.js` loaded), or `buffer.js` (which adopted the host's pool or made its own when its
/// load reached `createPool()`).
#[derive(Default)]
pub(crate) enum PoolOwner {
    #[default]
    Unborn,
    /// `[poolSize, poolOffset, poolBase, allocPool, allocBuffer]`, `buffer.js`'s pool state.
    Host(RootId),
    Library,
}

/// The positions of `PoolOwner::Host`'s state.
#[repr(usize)]
enum PoolSlot {
    Size,
    Offset,
    Base,
    Pool,
    Buffer,
}

impl PoolSlot {
    const COUNT: usize = Self::Buffer as usize + 1;
}

/// The `buffer` module (`buffer_module`), over the canonical `Buffer`.
pub(crate) fn module(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let buffer = fast_buffer_class(c)?;
    super::buffer_module::exports(c, buffer)
}

/// Installs `globalThis.Buffer` as Node's accessor pair (non-enumerable getter `get` and
/// setter `set` over one binding) and the canonical `NodeBuffer` alias. The `buffer` module is
/// built on the first read of either, not at start-up; the getter then holds the constructor
/// that read loaded, as Node's holds the one its bootstrap loaded.
pub(crate) fn install_global(c: &mut Context<'_>) -> Result<(), RootedError> {
    let global = c.global_root()?;
    // `Buffer`'s accessor pair shares one slot: unbound, the getter builds the class; a set
    // replaces it.
    let slot = c.null_object_rooted()?;
    let getter = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("bufferGlobalGet"),
        "get",
        slot,
    )?;
    let setter = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("bufferGlobalSet"),
        "set",
        slot,
    )?;
    let no = c.boolean(false);
    let yes = c.boolean(true);
    let descriptor = c.null_object_rooted()?;
    c.assign_named_property_rooted(descriptor, "get", getter)?;
    c.assign_named_property_rooted(descriptor, "set", setter)?;
    c.assign_named_property_rooted(descriptor, "enumerable", no)?;
    c.assign_named_property_rooted(descriptor, "configurable", yes)?;
    let key = c.string_rooted("Buffer");
    c.define_property_descriptor_rooted(global, key, descriptor)?;
    let load = c.host_function_named(
        crate::host::shared_vm::operation!("bufferConstructor"),
        "get",
    )?;
    let descriptor = c.null_object_rooted()?;
    c.assign_named_property_rooted(descriptor, "get", load)?;
    c.assign_named_property_rooted(descriptor, "enumerable", no)?;
    c.assign_named_property_rooted(descriptor, "configurable", yes)?;
    let key = c.string_rooted("NodeBuffer");
    c.define_property_descriptor_rooted(global, key, descriptor)?;
    Ok(())
}

/// The slot key behind the global `Buffer` accessor.
const GLOBAL_BUFFER_SLOT: &str = "value";

/// `globalThis.Buffer`'s getter.
pub(crate) fn global_get(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let slot = c.host_function_data()?;
    if c.has_own_property_rooted(slot, GLOBAL_BUFFER_SLOT)? {
        return get(c, slot, GLOBAL_BUFFER_SLOT);
    }
    let buffer = fast_buffer_class(c)?;
    c.assign_named_property_rooted(slot, GLOBAL_BUFFER_SLOT, buffer)?;
    Ok(buffer)
}

/// `globalThis.Buffer`'s setter.
pub(crate) fn global_set(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let slot = c.host_function_data()?;
    let value = match args.first() {
        Some(value) => *value,
        None => c.undefined(),
    };
    c.assign_named_property_rooted(slot, GLOBAL_BUFFER_SLOT, value)?;
    Ok(c.undefined())
}

/// The canonical FastBuffer class, made on first use by the host or by `internal/buffer.js`
/// (which Node's library loads without `buffer.js` too, for `TextDecoder` or streams). Its
/// prototype gets `Buffer.prototype`'s members as pending properties whose first
/// observation loads `buffer.js`; when `buffer.js` is the loader, its first write to the
/// prototype materializes them.
fn fast_buffer_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let shared = node_state(c);
    if let Some(buffer) = shared
        .borrow()
        .apis
        .builtin_cache
        .get(FAST_BUFFER_CACHE)
        .copied()
    {
        return Ok(buffer);
    }
    let buffer = super::buffer_module::build_class(c)?;
    let buffer = c.retain(buffer)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(FAST_BUFFER_CACHE.to_owned(), buffer);
    Ok(buffer)
}

/// Whether `Buffer.allocUnsafe(size)` takes its bytes from the shared pool
/// (`size < Buffer.poolSize >>> 1`); a larger buffer has a backing store of its own.
pub(crate) fn is_pooled(size: usize) -> bool {
    size < POOL_SIZE >> 1
}

/// `Buffer.allocUnsafe(size)` before `buffer.js` has loaded: Node's `allocate(size)` over a pool
/// the host holds for the library to adopt. `None` once the library owns the pool.
pub(crate) fn allocate_before_library(
    c: &mut Context<'_>,
    size: usize,
) -> Result<Option<RootId>, RootedError> {
    if matches!(
        node_state(c).borrow().modules.buffer_pool,
        PoolOwner::Library
    ) {
        return Ok(None);
    }
    let fast = fast_buffer_constructor(c)?;
    c.with_startup_intrinsics(|c| {
        if is_pooled(size) {
            allocate_pooled(c, fast, size).map(Some)
        } else {
            allocate_unpooled(c, fast, size).map(Some)
        }
    })
}

/// A pooled `allocate(size)`: a slice of the host's pool, which is replaced by a fresh pool
/// when the slice does not fit in what remains.
fn allocate_pooled(c: &mut Context<'_>, fast: RootId, size: usize) -> Result<RootId, RootedError> {
    let state = match node_state(c).borrow().modules.buffer_pool {
        PoolOwner::Host(state) => Some(state),
        PoolOwner::Unborn
        | PoolOwner::Library => None,
    };
    let mut state = match state {
        Some(state) => state,
        None => create_pool(c, fast)?,
    };
    if size > POOL_SIZE - pool_slot(c, state, PoolSlot::Offset)? {
        state = create_pool(c, fast)?;
    }
    let pool = get_slot(c, state, PoolSlot::Pool)?;
    let start = pool_slot(c, state, PoolSlot::Base)? + pool_slot(c, state, PoolSlot::Offset)?;
    let start = c.number(start as f64);
    let length = c.number(size as f64);
    let buffer = c.construct_rooted(fast, fast, &[pool, start, length])?;
    let offset = pool_slot(c, state, PoolSlot::Offset)? + size;
    // `alignPool`.
    let offset = offset.next_multiple_of(POOL_SLICE_ALIGNMENT);
    let offset = c.number(offset as f64);
    set_slot(c, state, PoolSlot::Offset, offset)?;
    Ok(buffer)
}

/// An unpooled `allocate(size)`: a heap-sized buffer, or one over a backing store of its own.
fn allocate_unpooled(
    c: &mut Context<'_>,
    fast: RootId,
    size: usize,
) -> Result<RootId, RootedError> {
    let length = c.number(size as f64);
    if size <= HEAP_BUFFER_LIMIT {
        return c.construct_rooted(fast, fast, &[length]);
    }
    let backing = unsafe_array_buffer(c, length)?;
    c.construct_rooted(fast, fast, &[backing])
}

/// `createPool()`: a pool-sized FastBuffer aligned inside a padded, untransferable ArrayBuffer.
fn create_pool(c: &mut Context<'_>, fast: RootId) -> Result<RootId, RootedError> {
    let padded = c.number((POOL_SIZE + POOL_ALIGNMENT.max(MIN_ALIGNMENT_PADDING)) as f64);
    let pool = unsafe_array_buffer(c, padded)?;
    let base = c.array_buffer_aligned_offset_rooted(pool, POOL_ALIGNMENT)?;
    let start = c.number(base as f64);
    let length = c.number(POOL_SIZE as f64);
    let buffer = c.construct_rooted(fast, fast, &[pool, start, length])?;
    // `markAsUntransferable(allocPool)`.
    let util = crate::modules::util_shared_vm::key_binding(c)?;
    let symbols = get(c, util, "privateSymbols")?;
    let untransferable = get(c, symbols, "untransferable_object_private_symbol")?;
    let marked = c.boolean(true);
    c.assign_property_rooted(pool, untransferable, marked)?;
    c.mark_untransferable_rooted(pool)?;
    let size = c.number(POOL_SIZE as f64);
    let offset = c.number(0.0);
    let mut slots = [size; PoolSlot::COUNT];
    slots[PoolSlot::Size as usize] = size;
    slots[PoolSlot::Offset as usize] = offset;
    slots[PoolSlot::Base as usize] = start;
    slots[PoolSlot::Pool as usize] = pool;
    slots[PoolSlot::Buffer as usize] = buffer;
    let state = c.array_rooted(&slots)?;
    let retained = c.retain(state)?;
    let shared = node_state(c);
    let previous = std::mem::replace(
        &mut shared.borrow_mut().modules.buffer_pool,
        PoolOwner::Host(retained),
    );
    if let PoolOwner::Host(previous) = previous {
        c.release_root(previous);
    }
    Ok(retained)
}

/// `createUnsafeArrayBuffer(size)`.
fn unsafe_array_buffer(c: &mut Context<'_>, length: RootId) -> Result<RootId, RootedError> {
    let global = c.global_root()?;
    let constructor = get(c, global, "ArrayBuffer")?;
    c.construct_rooted(constructor, constructor, &[length])
}

fn get_slot(c: &mut Context<'_>, state: RootId, slot: PoolSlot) -> Result<RootId, RootedError> {
    get(c, state, &(slot as usize).to_string())
}

fn pool_slot(c: &mut Context<'_>, state: RootId, slot: PoolSlot) -> Result<usize, RootedError> {
    let value = get_slot(c, state, slot)?;
    Ok(c.to_number(value)? as usize)
}

fn set_slot(
    c: &mut Context<'_>,
    state: RootId,
    slot: PoolSlot,
    value: RootId,
) -> Result<(), RootedError> {
    c.assign_named_property_rooted(state, &(slot as usize).to_string(), value)
}

/// The `buffer` module's `Buffer`, building the module on first use.
pub(crate) fn constructor(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    fast_buffer_class(c)
}

/// The canonical FastBuffer, loading the buffer module on first use.
pub(crate) fn fast_buffer(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    fast_buffer_class(c)
}

/// A new Buffer holding a copy of `bytes`. A class's `prototype` is non-writable and
/// non-configurable, so FastBuffer's is read rather than stored again.
/// The bytes of an ArrayBuffer view, or none when the value is not a view.
pub(crate) fn view_bytes(c: &mut Context<'_>, value: RootId) -> Vec<u8> {
    c.view_bytes_rooted(value).unwrap_or_default()
}

pub(crate) fn from_bytes(c: &mut Context<'_>, bytes: &[u8]) -> Result<RootId, RootedError> {
    from_vec(c, bytes.to_vec())
}

/// A Buffer whose backing store takes ownership of `bytes`.
pub(crate) fn from_vec(c: &mut Context<'_>, bytes: Vec<u8>) -> Result<RootId, RootedError> {
    let fast = fast_buffer(c)?;
    let prototype = get(c, fast, "prototype")?;
    let value = c.uint8_array_from_rooted(bytes)?;
    if !c.set_prototype_rooted(value, prototype)? {
        return Err(RootedError::host(
            "New Buffer view rejected its intrinsic prototype",
        ));
    }
    Ok(value)
}

/// A string's bytes under a requested encoding (`Buffer.from(string, encoding)`'s policy):
/// undefined means UTF-8, and only Node's encoding names are accepted.
pub(crate) fn encode_bytes(
    c: &mut Context<'_>,
    input: RootId,
    encoding: Option<RootId>,
) -> Result<Vec<u8>, RootedError> {
    let Some(units) = c.string_code_units(input)? else {
        return Err(throw_plain_coded(
            c,
            Plain::TypeError,
            crate::modules::codes::INVALID_ARG_TYPE,
            "The \"string\" argument must be of type string",
        ));
    };
    let name = encoding_name(c, encoding)?;
    let Some(canonical) = super::buffer_codec::canonical_encoding(&name) else {
        return Err(throw_plain_coded(
            c,
            Plain::TypeError,
            crate::modules::codes::UNKNOWN_ENCODING,
            &format!("Unknown encoding: {name}"),
        ));
    };
    Ok(super::buffer_codec::encode_units(&units, canonical))
}

/// The encoding name a `Buffer.from` call asked for: UTF-8 when it is absent or undefined.
fn encoding_name(c: &mut Context<'_>, encoding: Option<RootId>) -> Result<String, RootedError> {
    let Some(encoding) = encoding.filter(|encoding| {
        !c.rooted_value(*encoding)
            .is_some_and(|value| value.is_undefined())
    }) else {
        return Ok("utf8".to_owned());
    };
    match c.string_text(encoding)? {
        Some(name) => Ok(name),
        None => Err(throw_plain_coded(
            c,
            Plain::TypeError,
            crate::modules::codes::INVALID_ARG_TYPE,
            "The \"encoding\" argument must be of type string",
        )),
    }
}

/// `PoolOwner` tags, in declaration order.
const POOL_UNBORN: u8 = 0;
const POOL_HOST: u8 = 1;
const POOL_LIBRARY: u8 = 2;

impl PoolOwner {
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        match *self {
            Self::Unborn => writer.u8(POOL_UNBORN),
            Self::Host(root) => {
                writer.u8(POOL_HOST);
                writer.root(root)?;
            }
            Self::Library => writer.u8(POOL_LIBRARY),
        }
        Ok(())
    }
    pub(crate) fn read_snapshot(
        &mut self,
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        *self = match reader.u8()? {
            POOL_UNBORN => Self::Unborn,
            POOL_HOST => Self::Host(reader.root()?),
            POOL_LIBRARY => Self::Library,
            _ => return Err("invalid snapshot buffer pool".into()),
        };
        Ok(())
    }
}
