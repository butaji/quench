//! Node IPC serialization (`json` and `advanced`) and duplex channel lifecycle. The channel's
//! state and I/O, outbound sends, inbound polling, message delivery and handle transfer are
//! child modules.
use crate::modules::host_members::define_value;
use crate::host::SharedNodeState;
use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{
    Accessor, AccessorName, Attrs, Key, Member, MethodData, install_members,
};
use crate::modules::js::{get, node_state, set};
use crate::modules::node_errors_shared_vm::{ErrorClass, plain_coded};
use channel::Phase;
use quench_runtime::{NativeContext, RootId, RootedError, Value};
use std::cell::RefCell;
use std::collections::VecDeque;
use crate::host::shared_vm::operation;
#[cfg(unix)]
use std::os::fd::OwnedFd;

#[path = "child_process_ipc_shared_vm/channel.rs"]
mod channel;
#[path = "child_process_ipc_shared_vm/delivery.rs"]
mod delivery;
#[path = "child_process_ipc_shared_vm/flow.rs"]
mod flow;
#[path = "child_process_ipc_shared_vm/handles.rs"]
mod handles;
#[path = "child_process_ipc_shared_vm/inbound.rs"]
mod inbound;
#[path = "child_process_ipc_shared_vm/outbound.rs"]
mod outbound;

pub(crate) use channel::IpcChannel;
pub(crate) use delivery::{complete, decode, emit, listener_reference};
pub(crate) use handles::close_transferred_handle;
#[cfg(unix)]
pub(crate) use handles::destroy_transferred_public_socket;
pub(crate) use inbound::poll;
pub(crate) use outbound::send;

const JSON_FRAME_DELIMITER: u8 = b'\n';
const PROCESS_OWNER: u64 = 0;
/// The child bootstrap variable naming the channel's serialization mode.
pub(crate) const SERIALIZATION_MODE_VARIABLE: &str = "NODE_CHANNEL_SERIALIZATION_MODE";
// Handle frames use a non-JSON prefix, leaving every existing message frame
// byte-for-byte compatible and avoiding collisions with guest message values.
#[cfg(unix)]
const HANDLE_FRAME_PREFIX: &[u8] = b"\0QUENCH_NODE_HANDLE_V1\0";

/// `options.serialization`: how messages are framed and encoded on the channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Serialization {
    /// JSON text frames, each ended by a newline.
    #[default]
    Json,
    /// Length-prefixed V8 value payloads (`internalBinding('ipc_serdes')`).
    Advanced,
}

impl Serialization {
    pub(crate) fn from_mode(mode: &str) -> Option<Self> {
        [Self::Json, Self::Advanced]
            .into_iter()
            .find(|serialization| serialization.mode() == mode)
    }

    pub(crate) fn mode(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Advanced => "advanced",
        }
    }

    /// The length of the next complete frame in `input` and its payload range.
    fn frame(self, input: &[u8]) -> Option<(usize, std::ops::Range<usize>)> {
        match self {
            Self::Json => input
                .iter()
                .position(|byte| *byte == JSON_FRAME_DELIMITER)
                .map(|end| (end + 1, 0..end)),
            Self::Advanced => {
                let header = input.get(..super::ipc_serdes_shared_vm::FRAME_HEADER_BYTES)?;
                let payload = u32::from_be_bytes(header.try_into().ok()?) as usize;
                let size = super::ipc_serdes_shared_vm::FRAME_HEADER_BYTES + payload;
                (input.len() >= size)
                    .then_some((size, super::ipc_serdes_shared_vm::FRAME_HEADER_BYTES..size))
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) channel: Option<IpcChannel>,
    parse: Option<RootId>,
    stringify: Option<RootId>,
    /// Received payloads, consumed in order by `ipcDecode`.
    received: VecDeque<ReceivedMessage>,
}

/// A received payload awaiting `ipcDecode`, and whether its frame carried a handle: in
/// `json` mode a `HANDLE_FRAME_PREFIX` marks it, in `advanced` mode the descriptor itself.
struct ReceivedMessage {
    serialization: Serialization,
    bytes: Vec<u8>,
    carries_handle: bool,
    #[cfg(unix)]
    descriptor: Option<OwnedFd>,
}

fn channel(state: &mut SharedNodeState, owner: u64) -> Option<&mut IpcChannel> {
    if owner == PROCESS_OWNER {
        state.process.ipc.channel.as_mut()
    } else {
        state.child_processes.get_mut(owner)?.ipc.as_mut()
    }
}

pub(crate) fn initialize(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    #[cfg(unix)]
    if let Some(fd) = std::env::var("NODE_CHANNEL_FD")
        .ok()
        .and_then(|fd| fd.parse::<i32>().ok())
        .filter(|fd| *fd >= 0)
    {
        let serialization = std::env::var(SERIALIZATION_MODE_VARIABLE)
            .ok()
            .and_then(|mode| Serialization::from_mode(&mode))
            .unwrap_or_default();
        open_process_channel(context, fd, serialization)?;
    }
    Ok(())
}

/// Which of the realm's startup `JSON` functions an IPC channel's `json` serialization calls.
#[derive(Clone, Copy)]
pub(crate) enum JsonFunction {
    Parse,
    Stringify,
}

/// The startup `JSON.parse` or `JSON.stringify`, captured on a channel's first JSON message:
/// script's later replacements never reach a channel, as Node's captured primordials do not,
/// and a run without IPC never builds the `JSON` namespace for it.
pub(crate) fn json_function(
    context: &mut NativeContext<'_>,
    function: JsonFunction,
) -> Result<RootId, RootedError> {
    let state = node_state(context);
    let held = {
        let state = state.borrow();
        match function {
            JsonFunction::Parse => state.process.ipc.parse,
            JsonFunction::Stringify => state.process.ipc.stringify,
        }
    };
    if let Some(held) = held {
        return Ok(held);
    }
    let name = match function {
        JsonFunction::Parse => "parse",
        JsonFunction::Stringify => "stringify",
    };
    let captured = context.with_startup_intrinsics(|context| {
        let global = context.global_root()?;
        let key = context.string_rooted("JSON");
        let json = context.get_property_rooted(global, key)?;
        let key = context.string_rooted(name);
        context.get_property_rooted(json, key)
    })?;
    let captured = context.retain(captured)?;
    let mut state = state.borrow_mut();
    match function {
        JsonFunction::Parse => state.process.ipc.parse = Some(captured),
        JsonFunction::Stringify => state.process.ipc.stringify = Some(captured),
    }
    Ok(captured)
}

/// Makes the socket at `fd` the process's IPC channel. Only a socket is claimed: a
/// malformed bootstrap variable must never take ownership of an unrelated descriptor.
#[cfg(unix)]
fn open_process_channel(
    context: &mut NativeContext<'_>,
    fd: i32,
    serialization: Serialization,
) -> Result<(), RootedError> {
    use std::os::fd::FromRawFd;
    let mut kind: libc::c_int = 0;
    let mut length = std::mem::size_of_val(&kind) as libc::socklen_t;
    let valid = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_TYPE,
            (&mut kind as *mut libc::c_int).cast(),
            &mut length,
        )
    } == 0;
    if !valid {
        return Ok(());
    }
    let socket = unsafe { std::os::unix::net::UnixStream::from_raw_fd(fd) };
    socket
        .set_nonblocking(true)
        .map_err(|error| RootedError::host(error.to_string()))?;
    let mut channel = IpcChannel::new(socket, serialization);
    channel.counted_references = channel::CountedReferences::Process { count: 0.0 };
    node_state(context).borrow_mut().process.ipc.channel = Some(channel);
    Ok(())
}

/// `child_process._forkChild(fd, serializationMode)`: the IPC channel a forked child's
/// `process` sends and receives on.
#[cfg(unix)]
pub(crate) fn fork_child(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let fd = args.first().copied().unwrap_or(undefined);
    let fd = context.to_number(fd)? as i32;
    let mode = args.get(1).copied().unwrap_or(undefined);
    let serialization = match context.string_text(mode)? {
        Some(mode) => Serialization::from_mode(&mode).unwrap_or_default(),
        None => Serialization::default(),
    };
    open_process_channel(context, fd, serialization)?;
    activate_process(context)?;
    Ok(context.undefined())
}

/// Give `target` (a ChildProcess, or `process` in a forked child) the channel's surface:
/// `send`, `disconnect`, `connected`, and `channel`, an EventEmitter whose reference
/// methods and `fd` project the host channel.
pub(crate) fn install(
    context: &mut NativeContext<'_>,
    owner: u64,
    target: RootId,
) -> Result<(), RootedError> {
    let state = node_state(context);
    if channel(&mut state.borrow_mut(), owner).is_none() {
        return Ok(());
    }
    let owner = context.number(owner as f64);
    let data = context.array_rooted(&[owner, target])?;
    for (name, operation) in [
        ("send", marked_operation!("ipcSend")),
        ("disconnect", marked_operation!("ipcDisconnect")),
    ] {
        let function = context.host_function_named_with_data(operation.id(), name, data)?;
        set(context, target, name, function)?;
    }
    let control = install_control(context, &state, owner, target, data)?;
    set(context, target, "channel", control)?;
    let connected = context.boolean(true);
    set(context, target, "connected", connected)
}

/// The `channel` object of an installed target: an EventEmitter whose reference methods
/// and `fd` project the host channel.
fn install_control(
    context: &mut NativeContext<'_>,
    state: &RefCell<SharedNodeState>,
    owner: RootId,
    target: RootId,
    data: RootId,
) -> Result<RootId, RootedError> {
    let emitter_api = state
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("EventEmitter configuration missing"))?;
    let emitter = get(context, emitter_api, "emitterCtor")?;
    let control = context.construct_rooted(emitter, emitter, &[])?;
    for (name, operation, refed) in [
        ("ref", marked_operation!("ipcReference"), true),
        ("unref", marked_operation!("ipcReference"), false),
        ("refCounted", marked_operation!("ipcReferenceCounted"), true),
        (
            "unrefCounted",
            marked_operation!("ipcReferenceCounted"),
            false,
        ),
    ] {
        let refed = context.boolean(refed);
        let data = context.array_rooted(&[owner, target, refed])?;
        let function = context.host_function_named_with_data(operation.id(), name, data)?;
        define_value(context, control, name, function, Attrs::HIDDEN)?;
    }
    define_fd_getter(context, control, data)?;
    Ok(control)
}

/// The channel's `fd`: an enumerable, configurable getter on the `channel` object.
fn define_fd_getter(
    context: &mut NativeContext<'_>,
    control: RootId,
    data: RootId,
) -> Result<(), RootedError> {
    let fd = Member::Accessor(Accessor {
        key: Key::Name("fd"),
        getter: marked_operation!("ipcDescriptor"),
        setter: None,
        getter_data: MethodData::Capture(0),
        setter_data: MethodData::Plain,
        naming: AccessorName::Keyed,
    });
    install_members(context, control, &[fd], Attrs::ENUMERABLE, &[data])
}

/// A forked child's `process` channel: the surface, and listener counting that keeps the
/// channel referenced while `message` or `disconnect` listeners exist.
pub(crate) fn activate_process(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    let (process, open) = {
        let shared = node_state(context);
        let state = shared.borrow();
        (
            state.process.module,
            state
                .process
                .ipc
                .channel
                .as_ref()
                .is_some_and(|channel| !channel.closed()),
        )
    };
    let (Some(process), true) = (process, open) else {
        return Ok(());
    };
    install(context, PROCESS_OWNER, process)?;
    let control = get(context, process, "channel")?;
    let on = get(context, process, "on")?;
    for (event, name, add) in [
        ("newListener", "onNewListener", true),
        ("removeListener", "onRemoveListener", false),
    ] {
        let event = context.string_rooted(event);
        let add = context.boolean(add);
        let data = context.array_rooted(&[control, add])?;
        let callback = context.host_function_named_with_data(
            operation!("processIpcListenerReference"),
            name,
            data,
        )?;
        context.call_rooted(on, process, &[event, callback])?;
    }
    Ok(())
}

pub(crate) fn take_socket(
    context: &mut NativeContext<'_>,
    fd: i32,
) -> Option<std::os::unix::net::UnixStream> {
    let shared = node_state(context);
    let mut state = shared.borrow_mut();
    if let Some(channel) = state.process.ipc.channel.as_mut().filter(|c| c.fd() == fd) {
        return channel.take_socket();
    }
    for child in state.child_processes.values_mut() {
        if let Some(channel) = child.ipc.as_mut().filter(|c| c.fd() == fd) {
            return channel.take_socket();
        }
    }
    None
}

pub(crate) fn descriptor(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let (owner, _) = owner(context)?;
    let state = node_state(context);
    let fd = channel(&mut state.borrow_mut(), owner)
        .filter(|channel| !channel.closed())
        .map_or(-1, |channel| channel.fd());
    Ok(context.number(fd as f64))
}

fn owner(context: &mut NativeContext<'_>) -> Result<(u64, RootId), RootedError> {
    let data = context.host_function_data()?;
    let key = context.string_rooted("0");
    let id = context.get_property_rooted(data, key)?;
    let id = context
        .rooted_value(id)
        .and_then(Value::as_number)
        .ok_or_else(|| RootedError::host("IPC owner is missing"))? as u64;
    let key = context.string_rooted("1");
    Ok((id, context.get_property_rooted(data, key)?))
}

pub(crate) fn disconnect(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let (owner, target) = owner(context)?;
    let state = node_state(context);
    let connected = channel(&mut state.borrow_mut(), owner).is_some_and(|channel| {
        match std::mem::replace(&mut channel.phase, Phase::Closed { reported: false }) {
            Phase::Open(transport) => {
                channel.phase = Phase::Disconnecting(transport);
                true
            }
            phase => {
                channel.phase = phase;
                false
            }
        }
    });
    if !connected {
        let error = plain_coded(
            context,
            ErrorClass::Error,
            crate::modules::codes::IPC_DISCONNECTED,
            "IPC channel is already disconnected",
        )?;
        let key = context.string_rooted("emit");
        let emit = context.get_property_rooted(target, key)?;
        let event = context.string_rooted("error");
        context.call_rooted(emit, target, &[event, error])?;
    } else {
        let connected = context.boolean(false);
        set(context, target, "connected", connected)?;
    }
    Ok(context.undefined())
}

pub(crate) fn reference(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let (owner, _) = owner(context)?;
    let data = context.host_function_data()?;
    let key = context.string_rooted("2");
    let refed = context.get_property_rooted(data, key)?;
    let refed = context.truthy_rooted(refed)?;
    let state = node_state(context);
    if let Some(channel) = channel(&mut state.borrow_mut(), owner) {
        channel.reference = Some(refed);
    }
    Ok(context.undefined())
}

pub(crate) fn has_work(state: &SharedNodeState) -> bool {
    let Some(channel) = state
        .process
        .ipc
        .channel
        .as_ref()
        .filter(|channel| !channel.closed())
    else {
        return false;
    };
    !channel.writes.is_empty()
        || !channel.completed.is_empty()
        || matches!(channel.phase, Phase::Disconnecting(_))
        || channel
            .reference
            .unwrap_or_else(|| channel.counted_references.referenced())
}

pub(crate) fn reference_counted(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let (owner, _) = owner(context)?;
    let data = context.host_function_data()?;
    let key = context.string_rooted("2");
    let add = context.get_property_rooted(data, key)?;
    let add = context.truthy_rooted(add)?;
    let state = node_state(context);
    if let Some(channel) = channel(&mut state.borrow_mut(), owner) {
        channel.counted_references.change(add);
    }
    Ok(context.undefined())
}

crate::host::startup_snapshot::snap_fields!(State {
    channel,
    parse,
    stringify,
    received,
} quiescent(channel.is_none() && received.is_empty(), "an IPC channel") snapped(parse, stringify));

