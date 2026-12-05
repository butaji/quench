//! Genuine PipeWrap over the single owned Unix IPC transport: the endpoint table and its
//! binding. The operations live in `pipe_binding/`: handles, writes, lifecycle, reads and the
//! event-loop progress.
use super::{
    ipc_pipe::Pipe,
    native_async_wrap::{Resource, View},
};
use crate::host::NodeHost;
use crate::modules::js::{Context, define, functions, get, node_state};
use quench_runtime::{HostWeakRoot, RootId, RootedError, Runtime};
use std::{collections::HashMap, os::unix::net::UnixListener, path::PathBuf};

#[path = "pipe_binding/event_loop.rs"]
mod event_loop;
#[path = "pipe_binding/handles.rs"]
mod handles;
#[path = "pipe_binding/lifecycle.rs"]
mod lifecycle;
#[path = "pipe_binding/reads.rs"]
mod reads;
#[path = "pipe_binding/writes.rs"]
mod writes;

pub(crate) use event_loop::{has_work, poll};
pub(crate) use handles::{
    adopt, bind, construct, fd, has_ref, open, queue, read_start, read_stop, ref_handle,
    unref_handle,
};
pub(crate) use lifecycle::{close, detach, is_closed};
pub(crate) use reads::{prepare_read, read_complete};
pub(crate) use writes::{write_buffer, write_complete, write_utf8};

#[derive(Default)]
pub(crate) struct State {
    identities: Vec<(HostWeakRoot, u64)>,
    entries: HashMap<u64, Entry>,
    reads: HashMap<u64, super::ipc_pipe::Chunk>,
    next_read: u64,
}
struct Entry {
    owner: RootId,
    resource: Resource,
    pipe: Option<Pipe<WriteRequest>>,
    bound_listener: Option<UnixListener>,
    bound_path: Option<PathBuf>,
    referenced: bool,
    closing: bool,
}
struct WriteRequest {
    root: RootId,
    lease: super::stream_binding::RequestLease,
}
fn err(c: &mut Context<'_>, message: &str) -> Result<RootedError, RootedError> {
    let e = c.type_error_rooted(message)?;
    Ok(c.throw(e))
}
fn identity(c: &mut Context<'_>, r: RootId) -> Result<Option<u64>, RootedError> {
    let ids = node_state(c).borrow().native_pipe.identities.clone();
    for (w, id) in ids {
        if let Some(o) = c.resolve_host_weak_root(w) {
            if c.strict_equal_rooted(o, r)? {
                return Ok(Some(id));
            }
        }
    }
    Ok(None)
}
fn id(c: &mut Context<'_>, r: RootId) -> Result<u64, RootedError> {
    identity(c, r)?.ok_or_else(|| RootedError::host("Illegal Pipe invocation"))
}
pub(crate) fn resource_view(c: &mut Context<'_>, r: RootId) -> Result<View, RootedError> {
    let Some(id) = identity(c, r)? else {
        return Ok(View::NotNative);
    };
    Ok(node_state(c)
        .borrow()
        .native_pipe
        .entries
        .get(&id)
        .map_or(View::Detached, |e| View::Active(e.resource)))
}

/// The negated errno of a failed operation, `EIO` when the error carries none.
fn error_status(error: &std::io::Error) -> i32 {
    -error.raw_os_error().unwrap_or(libc::EIO)
}

/// `PipeWrap`'s binding, built once per runtime.
pub(crate) fn binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0binding:pipe_wrap", build_binding)
}

fn build_binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    super::stream_binding::binding(c)?;
    let b = c.object_rooted()?;
    let ctor = c.host_constructor_named(
        crate::host::shared_vm::operation!("nativePipeConstruct"),
        "Pipe",
    )?;
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0native:PipeConstructor", |_| {
        Ok(ctor)
    })?;
    let p = get(c, ctor, "prototype")?;
    let parent = super::tcp_binding::libuv_prototype(c)?;
    c.set_prototype_rooted(p, parent)?;
    functions(c, p, &PIPE_METHODS)?;
    define_handle_getters(c, p)?;
    define(c, b, "Pipe", ctor)?;
    define_pipe_constants(c, b)?;
    Ok(b)
}

/// `Pipe.prototype`'s methods, in Node's order.
const PIPE_METHODS: [(&str, crate::host::shared_vm::MarkedOperation); 10] = [
    (
        "open",
        crate::host::shared_vm::marked_operation!("nativePipeOpen"),
    ),
    (
        "bind",
        crate::host::shared_vm::marked_operation!("nativePipeBind"),
    ),
    (
        "readStart",
        crate::host::shared_vm::marked_operation!("nativePipeReadStart"),
    ),
    (
        "readStop",
        crate::host::shared_vm::marked_operation!("nativePipeReadStop"),
    ),
    (
        "writeUtf8String",
        crate::host::shared_vm::marked_operation!("nativePipeWriteUtf8"),
    ),
    (
        "writeBuffer",
        crate::host::shared_vm::marked_operation!("nativePipeWriteBuffer"),
    ),
    (
        "close",
        crate::host::shared_vm::marked_operation!("nativePipeClose"),
    ),
    (
        "ref",
        crate::host::shared_vm::marked_operation!("nativePipeRef"),
    ),
    (
        "unref",
        crate::host::shared_vm::marked_operation!("nativePipeUnref"),
    ),
    (
        "hasRef",
        crate::host::shared_vm::marked_operation!("nativePipeHasRef"),
    ),
];

/// The `fd` and `writeQueueSize` getters: enumerable and configurable on the prototype.
fn define_handle_getters(c: &mut Context<'_>, p: RootId) -> Result<(), RootedError> {
    for (name, op) in [
        (
            "fd",
            crate::host::shared_vm::marked_operation!("nativePipeFd"),
        ),
        (
            "writeQueueSize",
            crate::host::shared_vm::marked_operation!("nativePipeQueue"),
        ),
    ] {
        let f = c.host_function(op.id())?;
        let d = c.object_rooted()?;
        define(c, d, "get", f)?;
        let yes = c.boolean(true);
        define(c, d, "enumerable", yes)?;
        define(c, d, "configurable", yes)?;
        let k = c.string_rooted(name);
        c.define_property_descriptor_rooted(p, k, d)?;
    }
    Ok(())
}

/// The `PipeConstants` type values: `SOCKET`, `SERVER` and `IPC`.
const PIPE_TYPES: [(&str, f64); 3] = [("SOCKET", 0.0), ("SERVER", 1.0), ("IPC", 2.0)];

fn define_pipe_constants(c: &mut Context<'_>, b: RootId) -> Result<(), RootedError> {
    let constants = c.object_rooted()?;
    for (name, value) in PIPE_TYPES {
        let value = c.number(value);
        define(c, constants, name, value)?;
    }
    define(c, b, "constants", constants)?;
    Ok(())
}

/// Teardown abandons native work without invoking guest callbacks.
pub(crate) fn cleanup(runtime: &mut Runtime<NodeHost>) {
    let shared = runtime.host_mut().shared_state();
    let state = std::mem::take(&mut shared.borrow_mut().native_pipe);
    for (weak, _) in state.identities {
        runtime.release_host_weak_root(weak);
    }
    for (_, mut entry) in state.entries {
        if let Some(pipe) = &mut entry.pipe {
            for completion in pipe.close() {
                runtime.release_root(completion.request.root);
            }
        }
        drop(entry.bound_listener);
        if let Some(path) = entry.bound_path {
            let _ = std::fs::remove_file(path);
        }
        runtime.release_root(entry.owner);
        super::async_hooks_shared_vm::clear_context(runtime, &shared, entry.resource.id);
    }
    // state.reads drops every not-yet-materialized received OwnedFd.
}

impl State {
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut quench_runtime::SnapshotWriter<'_>,
    ) -> Result<(), String> {
        use crate::host::startup_snapshot::{HostSnap, require_quiescent};
        let Self {
            identities,
            entries,
            reads,
            next_read,
        } = self;
        require_quiescent(
            identities.is_empty() && entries.is_empty() && reads.is_empty(),
            "a pipe",
        )?;
        next_read.write(writer)
    }
    pub(crate) fn read_snapshot(
        &mut self,
        reader: &mut quench_runtime::SnapshotReader<'_, '_>,
    ) -> Result<(), String> {
        self.next_read = crate::host::startup_snapshot::HostSnap::read(reader)?;
        Ok(())
    }
}
