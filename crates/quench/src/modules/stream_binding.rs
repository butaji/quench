//! Genuine native request and onread projection for raw StreamBase handles.
use super::native_async_wrap::{Provider, Resource, View};
use super::net_shared_vm as net;
use crate::host::NodeHost;
use crate::modules::js::{Context, THIRD_ARGUMENT, get, node_state, set};
use quench_runtime::{HostWeakRoot, RootId, RootedError};
use quench_runtime::dense_map::FlatMap;
use std::{cell::Cell, collections::VecDeque, rc::Rc};
#[path = "stream_binding/requests.rs"]
mod requests;

pub(crate) use requests::{activate_request, retire_unqueued_request};
use requests::{active_parent, request_lease, retain_request};
pub(crate) use requests::{connect_wrap, connect4, connect6, shutdown, shutdown_wrap};

#[derive(Default)]
pub(crate) struct State {
    pub(crate) readers: FlatMap<u64, RootId>,
    pub(crate) requests: VecDeque<(RootId, PendingRequest)>,
    identities: Vec<RequestBrand>,
    array: Option<RootId>,
    buffer_getter: Option<RootId>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RequestKind {
    Write,
    Connect,
    Shutdown,
}
/// The brand and admitted IO token share this one request state. Callback
/// execution metadata is a projection, not an independent resource owner.
#[derive(Clone)]
pub(crate) struct RequestLease(Rc<Cell<Option<Resource>>>);
impl RequestLease {
    pub(crate) fn resource(&self) -> Option<Resource> {
        self.0.get()
    }
}
#[derive(Clone)]
struct RequestBrand {
    weak: HostWeakRoot,
    kind: RequestKind,
    lease: RequestLease,
}
pub(crate) struct PendingRequest {
    pub(crate) kind: RequestKind,
    pub(crate) socket: u64,
    pub(crate) handle: RootId,
    pub(crate) lease: RequestLease,
}
pub(crate) const UV_EOF: i32 = -4095;
const READ_BYTES_OR_ERROR: usize = 0;
const ARRAY_BUFFER_OFFSET: usize = 1;
const BYTES: usize = 2;
const ASYNC: usize = 3;
const ERROR: usize = 4;
const FIELDS: usize = 5;
fn field(c: &mut Context<'_>, index: usize, value: i32) -> Result<(), RootedError> {
    let a = node_state(c)
        .borrow()
        .native
        .stream
        .array
        .ok_or_else(|| RootedError::host("streamBaseState unavailable"))?;
    let v = c.number(f64::from(value));
    set(c, a, &index.to_string(), v)
}
pub(crate) fn binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0binding:stream_wrap", |c| {
        let (array, buffer_getter) = startup_array_and_getter(c)?;
        let a = c.retain(array)?;
        let getter = c.retain(buffer_getter)?;
        let shared = node_state(c);
        shared.borrow_mut().native.stream.array = Some(a);
        shared.borrow_mut().native.stream.buffer_getter = Some(getter);
        let b = c.object_rooted()?;
        set(c, b, "streamBaseState", array)?;
        for (n, i) in [
            ("kReadBytesOrError", READ_BYTES_OR_ERROR),
            ("kArrayBufferOffset", ARRAY_BUFFER_OFFSET),
            ("kBytesWritten", BYTES),
            ("kLastWriteWasAsync", ASYNC),
            ("kLastWriteErr", ERROR),
        ] {
            let v = c.number(i as f64);
            set(c, b, n, v)?;
        }
        let w = c.host_constructor_named(
            crate::host::shared_vm::operation!("nativeStreamWriteWrap"),
            "WriteWrap",
        )?;
        attach_wrap_class(c, b, "WriteWrap", w)?;
        let shutdown = c.host_constructor_named(
            crate::host::shared_vm::operation!("nativeStreamShutdownWrap"),
            "ShutdownWrap",
        )?;
        attach_wrap_class(c, b, "ShutdownWrap", shutdown)?;
        Ok(b)
    })
}
/// The streamBaseState Int32Array and the intrinsic ArrayBuffer `buffer` getter.
fn startup_array_and_getter(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    c.with_startup_intrinsics(|c| {
        let g = c.global_root()?;
        let ctor = get(c, g, "Int32Array")?;
        let count = c.number(FIELDS as f64);
        let array = c.construct_rooted(ctor, ctor, &[count])?;
        let u8 = get(c, g, "Uint8Array")?;
        let p = get(c, u8, "prototype")?;
        let p = c.prototype_rooted(p)?;
        let k = c.string_rooted("buffer");
        let d = c.own_property_descriptor_rooted(p, k)?;
        let getter = get(c, d, "get")?;
        Ok((array, getter))
    })
}
/// Exposes a wrap constructor on the binding and chains its prototype to the async wrap base.
fn attach_wrap_class(
    c: &mut Context<'_>,
    binding: RootId,
    name: &str,
    constructor: RootId,
) -> Result<(), RootedError> {
    let prototype = get(c, constructor, "prototype")?;
    let base = super::native_async_wrap::prototype(c)?;
    c.set_prototype_rooted(prototype, base)?;
    set(c, binding, name, constructor)
}
pub(crate) fn write_wrap(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    register_request(c, receiver, RequestKind::Write)
}
fn register_request(
    c: &mut Context<'_>,
    receiver: RootId,
    kind: RequestKind,
) -> Result<RootId, RootedError> {
    let shared = node_state(c);
    let entries = std::mem::take(&mut shared.borrow_mut().native.stream.identities);
    let mut live = Vec::with_capacity(entries.len() + 1);
    for brand in entries {
        if c.resolve_host_weak_root(brand.weak).is_some() {
            live.push(brand);
        } else {
            c.release_host_weak_root(brand.weak);
        }
    }
    shared.borrow_mut().native.stream.identities = live;
    let identity = c.host_weak_root(receiver)?;
    node_state(c)
        .borrow_mut()
        .native
        .stream
        .identities
        .push(RequestBrand {
            weak: identity,
            kind,
            lease: RequestLease(Rc::new(Cell::new(None))),
        });
    Ok(receiver)
}
pub(crate) fn request_has_kind(
    c: &mut Context<'_>,
    request: RootId,
    kind: RequestKind,
) -> Result<bool, RootedError> {
    let ids = node_state(c).borrow().native.stream.identities.clone();
    for brand in ids {
        if brand.kind != kind {
            continue;
        }
        if let Some(value) = c.resolve_host_weak_root(brand.weak) {
            if c.strict_equal_rooted(value, request)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
pub(crate) fn write_buffer(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = super::net_reference_shared_vm::handle_id(c, receiver)?;
    let request = args.first().copied().unwrap_or_else(|| c.undefined());
    if !request_has_kind(c, request, RequestKind::Write)? {
        let e = c.type_error_rooted("Invalid WriteWrap request")?;
        return Err(c.throw(e));
    }
    let input = args.get(1).copied().unwrap_or_else(|| c.undefined());
    let bytes = c
        .view_bytes_rooted(input)
        .ok_or_else(|| RootedError::host("writeBuffer requires an ArrayBufferView"))?;
    binding(c)?;
    let shared = node_state(c);
    let admission = net::try_native_write(&mut shared.borrow_mut().tcp, socket, &bytes);
    let (asynchronous, error) = match admission {
        Ok(net::NativeWriteAdmission::Synchronous) => (false, 0),
        Err(error) => (false, write_errno(&error)),
        Ok(net::NativeWriteAdmission::Queued { written }) => {
            queue_write(c, receiver, socket, request, &bytes[written..])?
        }
    };
    publish_write_result(c, bytes.len(), asynchronous, error)?;
    Ok(c.number(f64::from(error)))
}
fn write_errno(error: &std::io::Error) -> i32 {
    -error.raw_os_error().unwrap_or(libc::EIO)
}
fn release_roots(c: &mut Context<'_>, request: RootId, handle: RootId) {
    c.release_root(request);
    c.release_root(handle);
}
/// Queues the unwritten tail of a write behind its request; returns (asynchronous, error).
fn queue_write(
    c: &mut Context<'_>,
    receiver: RootId,
    socket: u64,
    request: RootId,
    pending: &[u8],
) -> Result<(bool, i32), RootedError> {
    let shared = node_state(c);
    let parent = active_parent(c, receiver)?;
    let (request, handle) = retain_request(c, receiver, request, RequestKind::Write)?;
    let lease = match activate_request(c, request, RequestKind::Write, parent) {
        Ok(lease) => lease,
        Err(error) => {
            release_roots(c, request, handle);
            return Err(error);
        }
    };
    let result = net::queue_native_write(&mut shared.borrow_mut().tcp, socket, request, pending);
    match result {
        Ok(()) => {
            shared.borrow_mut().native.stream.requests.push_back((
                request,
                PendingRequest {
                    socket,
                    handle,
                    kind: RequestKind::Write,
                    lease,
                },
            ));
            Ok((true, 0))
        }
        Err(error) => {
            let retired = retire_unqueued_request(c, lease);
            release_roots(c, request, handle);
            retired?;
            Ok((false, write_errno(&error)))
        }
    }
}
/// Retain a raw native handle for the duration of its actual read request.
pub(crate) fn retain_reader(
    c: &mut Context<'_>,
    id: u64,
    handle: RootId,
) -> Result<(), RootedError> {
    let shared = node_state(c);
    let raw = !shared.borrow().net.sockets.contains_key(&id);
    if raw && !shared.borrow().native.stream.readers.contains_key(&id) {
        binding(c)?;
        let root = c.retain(handle)?;
        shared.borrow_mut().native.stream.readers.insert(id, root);
    }
    Ok(())
}
pub(crate) fn release_reader(c: &mut Context<'_>, id: u64) {
    let root = node_state(c).borrow_mut().native.stream.readers.remove(&id);
    if let Some(root) = root {
        c.release_root(root);
    }
}
pub(crate) fn read_start(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let id = super::net_reference_shared_vm::handle_id(c, receiver)?;
    let shared = node_state(c);
    let r = net::start_read(&mut shared.borrow_mut().tcp, id);
    if r.is_ok() {
        retain_reader(c, id, receiver)?;
    }
    Ok(c.number(
        r.err()
            .map_or(0, |e| -e.raw_os_error().unwrap_or(libc::EINVAL)) as f64,
    ))
}
pub(crate) fn read_stop(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let id = super::net_reference_shared_vm::handle_id(c, receiver)?;
    net::stop_read(&mut node_state(c).borrow_mut().tcp, id);
    release_reader(c, id);
    Ok(c.number(0.0))
}
/// Convert a trusted Latin1 carrier to intrinsic ArrayBuffer without guest constructors.
pub(crate) fn copy_read(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    binding(c)?;
    let units = c
        .string_code_units(args[0])?
        .ok_or_else(|| RootedError::host("native bytes missing"))?;
    let bytes = units.iter().map(|u| *u as u8).collect::<Vec<_>>();
    intrinsic_array_buffer(c, &bytes)
}

/// Intrinsic read carrier shared by TCP, IPC Pipe and protocol-owned streams.
pub(crate) fn intrinsic_array_buffer(
    c: &mut Context<'_>,
    bytes: &[u8],
) -> Result<RootId, RootedError> {
    let array = c.uint8_array_rooted(bytes)?;
    let getter = node_state(c)
        .borrow()
        .native
        .stream
        .buffer_getter
        .ok_or_else(|| RootedError::host("native buffer getter missing"))?;
    c.call_rooted(getter, array, &[])
}
/// Shared streamBaseState is updated at invocation, never while enqueueing reads.
pub(crate) fn deliver_read(
    c: &mut Context<'_>,
    handle: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let count = c.to_number(args[1])? as i32;
    let socket = c.to_number(args[THIRD_ARGUMENT])? as u64;
    let result = call_onread(c, handle, args[0], count, 0);
    net::release_delivery(&mut node_state(c).borrow_mut().tcp, socket);
    if count <= 0 {
        release_reader(c, socket);
    }
    result
}

/// Native completion preparation runs before MakeCallback's resource scope.
/// Node resolves the mutable slot here; absent write callbacks publish status
/// without before/after hooks. The Runtime caller owns invocation/finalization.
pub(crate) fn prepare_completion(
    c: &mut Context<'_>,
    request: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let callback = get(c, request, "oncomplete")?;
    if c.is_callable_rooted(callback)? {
        return Ok(callback);
    }
    if c.rooted_value(args[1]).and_then(|v| v.as_bool()) == Some(true) {
        set(c, request, "writeStatus", args[0])?;
    }
    Ok(c.undefined())
}

/// Publish canonical StreamBase fields immediately before invoking onread.
/// The caller must admit its current consumer first, then release its own
/// transport/protocol delivery credit even if the guest callback throws.
/// This primitive never acquires a reader or releases TCP-specific credit.
pub(crate) fn call_onread(
    c: &mut Context<'_>,
    handle: RootId,
    array_buffer: RootId,
    count: i32,
    offset: i32,
) -> Result<RootId, RootedError> {
    field(c, READ_BYTES_OR_ERROR, count)?;
    field(c, ARRAY_BUFFER_OFFSET, offset)?;
    let callback = get(c, handle, "onread")?;
    c.call_rooted(callback, handle, &[array_buffer])
}

/// One authority for the observable StreamBase write result fields.
pub(crate) fn publish_write_result(
    c: &mut Context<'_>,
    bytes: usize,
    asynchronous: bool,
    error: i32,
) -> Result<(), RootedError> {
    field(c, BYTES, bytes as i32)?;
    field(c, ASYNC, i32::from(asynchronous))?;
    field(c, ERROR, error)
}

pub(crate) fn resource_view(c: &mut Context<'_>, receiver: RootId) -> Result<View, RootedError> {
    Ok(match request_lease(c, receiver, None)? {
        None => View::NotNative,
        Some(lease) => match lease.resource() {
            None => View::Detached,
            Some(resource) => View::Active(resource),
        },
    })
}
pub(crate) fn detach_resource(
    shared: &Rc<std::cell::RefCell<crate::host::SharedNodeState>>,
    id: u64,
) {
    for brand in &shared.borrow().native.stream.identities {
        if brand
            .lease
            .resource()
            .is_some_and(|resource| resource.id == id)
        {
            brand.lease.0.set(None);
        }
    }
}

/// Environment cancellation releases request/read roots without guest callbacks.
pub(crate) fn cleanup_requests(runtime: &mut quench_runtime::Runtime<NodeHost>) {
    let shared = runtime.host_mut().shared_state();
    let (brands, requests, readers) = {
        let mut state = shared.borrow_mut();
        (
            std::mem::take(&mut state.native.stream.identities),
            std::mem::take(&mut state.native.stream.requests),
            std::mem::take(&mut state.native.stream.readers),
        )
    };
    for brand in brands {
        runtime.release_host_weak_root(brand.weak);
        if let Some(resource) = brand.lease.0.take() {
            super::async_hooks_shared_vm::clear_context(runtime, &shared, resource.id);
        }
    }
    for (request, pending) in requests {
        runtime.release_root(request);
        runtime.release_root(pending.handle);
    }
    for (_, reader) in readers {
        runtime.release_root(reader);
    }
}

impl State {
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        use quench_runtime::snapshot::Snap;
        use crate::host::startup_snapshot::require_quiescent;
        let Self {
            readers,
            requests,
            identities,
            array,
            buffer_getter,
        } = self;
        require_quiescent(
            readers.is_empty() && requests.is_empty() && identities.is_empty(),
            "a stream request",
        )?;
        array.snap(writer)?;
        buffer_getter.snap(writer)
    }
    pub(crate) fn read_snapshot(
        &mut self,
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        self.array = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.buffer_getter = quench_runtime::snapshot::Snap::unsnap(reader)?;
        Ok(())
    }
}
