//! UDPWrap native objects own genuine sockets and actual async identities.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::udp_transport::{Endpoint, Pending, SendMode, Submission};
use crate::host::shared_vm::marked_operation;
use crate::host::{NodeHost, SharedNodeState};
use crate::modules::js::{
    Context, FIFTH_ARGUMENT, FOURTH_ARGUMENT, THIRD_ARGUMENT, define, functions, get, node_state,
};
use quench_runtime::{HostWeakRoot, RootId, RootedError, Runtime, Value};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    net::SocketAddr,
    rc::Rc,
};
#[path = "udp_binding/lifecycle.rs"]
mod lifecycle;
#[path = "udp_binding/options.rs"]
mod options;
#[path = "udp_binding/resources.rs"]
mod resources;
#[path = "udp_binding/send_path.rs"]
mod send_path;
#[path = "udp_binding/socket_ops.rs"]
mod socket_ops;
#[path = "udp_binding/teardown.rs"]
mod teardown;
#[path = "udp_binding/wrap.rs"]
mod wrap;
pub(crate) use lifecycle::{close, deliver_send};
use lifecycle::{copy_root, deliver_read, retire_dead_brands, retire_dead_identities};
pub(crate) use options::{
    broadcast, join_membership, join_source_membership, leave_membership, leave_source_membership,
    multicast_interface, multicast_loop, multicast_ttl, ttl,
};
pub(crate) use resources::{detach_resource, resource_view};
#[cfg(unix)]
pub(crate) use resources::{duplicate_descriptor, from_owned_descriptor};
use send_path::{admit_async_send, find_send_brand, gather_chunks, send_mode};
pub(crate) use socket_ops::{
    connect4, connect6, disconnect, fd, has_ref, open, peer_name, queue_count, queue_size,
    recv_start, recv_stop, reference, sock_name,
};
pub(crate) use teardown::cleanup;
use wrap::{address, id, status, uint32_value};
pub(crate) use wrap::{construct, identity, send_wrap};
#[derive(Default)]
pub(crate) struct State {
    identities: Vec<(HostWeakRoot, u64)>,
    send_brands: Vec<SendBrand>,
    endpoints: HashMap<u64, Socket>,
    closed: HashMap<u64, Closed>,
}
struct Socket {
    owner: RootId,
    io: Endpoint<SendToken>,
    reader: Option<RootId>,
}
struct SendToken {
    request: RootId,
    handle: RootId,
    callback: bool,
    resource: Rc<Cell<Option<u64>>>,
}
#[derive(Clone)]
struct SendBrand {
    weak: HostWeakRoot,
    resource: Rc<Cell<Option<u64>>>,
}
enum Closed {
    WaitingNativeClose {
        handle: Option<RootId>,
        pending: VecDeque<Pending<SendToken>>,
    },
    Dispatching,
}
impl State {
    pub(crate) fn has_work(&self) -> bool {
        self.endpoints.values().any(|s| s.io.has_work())
    }
}

pub(crate) fn binding(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0binding:udp_wrap", |c| {
        let b = c.object_rooted()?;
        let constructor =
            c.host_constructor_named(crate::host::shared_vm::operation!("udpConstruct"), "UDP")?;
        crate::host::shared_vm::commonjs::cached_native_binding(
            c,
            "\0native:UDPConstructor",
            |_| Ok(constructor),
        )?;
        let prototype = get(c, constructor, "prototype")?;
        let handle = super::tcp_binding::handle_prototype(c)?;
        c.set_prototype_rooted(prototype, handle)?;
        wrap::install_socket_methods(c, prototype)?;
        wrap::install_datagram_methods(c, prototype)?;
        wrap::install_fd_accessor(c, prototype)?;
        install_members(
            c,
            b,
            &[Member::Data(Key::Name("UDP"), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[constructor],
        )?;
        wrap::install_send_wrap(c, b)?;
        wrap::install_constants(c, b)?;
        Ok(b)
    })
}
fn bind(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
    ipv6: bool,
) -> Result<RootId, RootedError> {
    let id = id(c, receiver)?;
    let Some(address) = address(c, args, ipv6)? else {
        return Ok(c.number(-f64::from(libc::EINVAL)));
    };
    let input = args
        .get(BIND_FLAGS_ARGUMENT)
        .copied()
        .unwrap_or_else(|| c.undefined());
    let flags = if c.rooted_value(input).is_some_and(|v| v.is_undefined()) {
        0
    } else {
        uint32_value(c, input)?
    };
    let shared = node_state(c);
    let result = shared
        .borrow_mut()
        .modules
        .udp
        .endpoints
        .get_mut(&id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))
        .and_then(|s| s.io.bind(address, flags));
    Ok(status(c, result))
}
pub(crate) fn bind4(c: &mut Context<'_>, r: RootId, a: &[RootId]) -> Result<RootId, RootedError> {
    bind(c, r, a, false)
}
pub(crate) fn bind6(c: &mut Context<'_>, r: RootId, a: &[RootId]) -> Result<RootId, RootedError> {
    bind(c, r, a, true)
}
/// The flags argument of `bind(address, port, flags)`.
const BIND_FLAGS_ARGUMENT: usize = THIRD_ARGUMENT;
/// Argument count of a send with a destination, and the slots of its port, address and flag.
const SEND_ARGUMENT_COUNT: usize = 6;
/// The slot of the byte count in a send's `(request, chunks, count, ...)` arguments.
const SEND_COUNT_ARGUMENT: usize = THIRD_ARGUMENT;
const SEND_PORT_ARGUMENT: usize = FOURTH_ARGUMENT;
const SEND_ADDRESS_ARGUMENT: usize = FIFTH_ARGUMENT;
const SEND_CALLBACK_ARGUMENT: usize = 5;
/// The callback flag of a send without a destination sits where the port would.
const SEND_WITHOUT_DESTINATION_FLAG_ARGUMENT: usize = FOURTH_ARGUMENT;
/// The sender's address, port and family slots in a delivered message's arguments.
const MESSAGE_ADDRESS_ARGUMENT: usize = THIRD_ARGUMENT;
const MESSAGE_PORT_ARGUMENT: usize = FOURTH_ARGUMENT;
const MESSAGE_FAMILY_ARGUMENT: usize = FIFTH_ARGUMENT;
/// The context object of a buffer-size call, after its size and receive flag.
const BUFFER_CONTEXT_ARGUMENT: usize = THIRD_ARGUMENT;

/// Destination and callback flag of a send request; `None` when the address is invalid.
fn send_target(
    c: &mut Context<'_>,
    args: &[RootId],
    ipv6: bool,
) -> Result<Option<(Option<SocketAddr>, bool)>, RootedError> {
    if args.len() != SEND_ARGUMENT_COUNT {
        let callback = args
            .get(SEND_WITHOUT_DESTINATION_FLAG_ARGUMENT)
            .copied()
            .is_some_and(|r| c.rooted_value(r).and_then(|v| v.as_bool()) == Some(true));
        return Ok(Some((None, callback)));
    }
    let Some(address) = address(
        c,
        &[args[SEND_ADDRESS_ARGUMENT], args[SEND_PORT_ARGUMENT]],
        ipv6,
    )?
    else {
        return Ok(None);
    };
    Ok(Some((
        Some(address),
        c.truthy_rooted(args[SEND_CALLBACK_ARGUMENT])?,
    )))
}

fn release_send_token(c: &mut Context<'_>, token: SendToken) {
    c.release_root(token.request);
    c.release_root(token.handle);
}

fn settle_send(
    c: &mut Context<'_>,
    shared: &Rc<RefCell<SharedNodeState>>,
    id: u64,
    request: RootId,
    result: Result<Submission<SendToken>, (SendToken, std::io::Error)>,
) -> Result<RootId, RootedError> {
    match result {
        Ok(Submission::Synchronous { token, sent }) => {
            release_send_token(c, token);
            Ok(c.number(sent as f64 + 1.0))
        }
        Err((token, error)) => {
            release_send_token(c, token);
            Ok(status(c, Err(error)))
        }
        Ok(Submission::Asynchronous) => {
            admit_async_send(c, shared, id, request)?;
            Ok(c.number(0.0))
        }
    }
}

fn send(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
    ipv6: bool,
) -> Result<RootId, RootedError> {
    let id = id(c, receiver)?;
    let request = args.first().copied().unwrap_or_else(|| c.undefined());
    let shared = node_state(c);
    let Some(resource) = find_send_brand(c, request)? else {
        let error = c.type_error_rooted("Invalid SendWrap request")?;
        return Err(c.throw(error));
    };
    let chunks = args.get(1).copied().unwrap_or_else(|| c.undefined());
    let count_input = args
        .get(SEND_COUNT_ARGUMENT)
        .copied()
        .unwrap_or_else(|| c.undefined());
    let count = c.to_number(count_input)? as usize;
    let bytes = gather_chunks(c, chunks, count)?;
    let Some((destination, callback)) = send_target(c, args, ipv6)? else {
        return Ok(c.number(-f64::from(libc::EINVAL)));
    };
    let mode = send_mode(&shared);
    let token = SendToken {
        request: c.retain(request)?,
        handle: c.retain(receiver)?,
        callback,
        resource,
    };
    let result = if let Some(socket) = shared.borrow_mut().modules.udp.endpoints.get_mut(&id) {
        socket.io.submit(token, bytes, destination, mode)
    } else {
        Err((token, std::io::Error::from_raw_os_error(libc::EBADF)))
    };
    settle_send(c, &shared, id, request, result)
}
pub(crate) fn send4(c: &mut Context<'_>, r: RootId, a: &[RootId]) -> Result<RootId, RootedError> {
    send(c, r, a, false)
}
pub(crate) fn send6(c: &mut Context<'_>, r: RootId, a: &[RootId]) -> Result<RootId, RootedError> {
    send(c, r, a, true)
}

pub(crate) fn deliver_message(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let nread = c.to_number(args[0])? as i32;
    let (buffer, address) = if nread < 0 {
        (c.undefined(), c.undefined())
    } else {
        let units = c
            .string_code_units(args[1])?
            .ok_or_else(|| RootedError::host("native UDP bytes missing"))?;
        let bytes = units.iter().map(|x| *x as u8).collect::<Vec<_>>();
        let buffer = super::buffer_shared_vm::from_bytes(c, &bytes)?;
        let address = c.object_rooted()?;
        install_members(
            c,
            address,
            &[
                Member::Data(Key::Name("address"), DataValue::Capture(0)),
                Member::Data(Key::Name("port"), DataValue::Capture(1)),
                Member::Data(Key::Name("family"), DataValue::Capture(2)),
            ],
            Attrs::ENUMERABLE,
            &[
                args[MESSAGE_ADDRESS_ARGUMENT],
                args[MESSAGE_PORT_ARGUMENT],
                args[MESSAGE_FAMILY_ARGUMENT],
            ],
        )?;
        (buffer, address)
    };
    let callback = get(c, receiver, "onmessage")?;
    c.call_rooted(callback, receiver, &[args[0], receiver, buffer, address])
}

/// The status and byte count a send callback receives.
fn send_args(runtime: &mut Runtime<NodeHost>, status: i32, size: usize) -> Vec<RootId> {
    vec![
        runtime.root(Value::number(f64::from(status))),
        runtime.root(Value::number(size as f64)),
    ]
}

fn queued_send(
    runtime: &mut Runtime<NodeHost>,
    shared: &Rc<RefCell<SharedNodeState>>,
    token: SendToken,
    size: usize,
    status: i32,
) -> Result<(), String> {
    runtime.release_root(token.handle);
    let id = token
        .resource
        .get()
        .expect("admitted async UDP send owns context");
    if !token.callback {
        super::async_hooks_shared_vm::complete_runtime_context(runtime, id);
        token.resource.set(None);
        runtime.release_root(token.request);
        return Ok(());
    }
    let resource = copy_root(runtime, token.request)?;
    let callback = runtime
        .host_function(crate::host::shared_vm::operation!("udpDeliverSend"))
        .map_err(|e| e.to_string())?;
    let args = send_args(runtime, status, size);
    shared.borrow_mut().scheduler.queue_shared_next_tick(
        super::shared_event_loop::SharedCallback {
            execution: Some(super::shared_event_loop::CallbackExecution {
                id,
                resource,
                lifetime: super::shared_event_loop::CallbackLifetime::Operation,
                optional_callback: None,
            }),
            callback,
            receiver: token.request,
            args,
        },
    );
    Ok(())
}
/// The errno-style status of a completed send: zero on success.
fn send_status(result: std::io::Result<usize>) -> i32 {
    result
        .err()
        .map_or(0, |e| -e.raw_os_error().unwrap_or(libc::EIO))
}

pub(crate) fn poll(
    runtime: &mut Runtime<NodeHost>,
    shared: &Rc<RefCell<SharedNodeState>>,
) -> Result<bool, String> {
    retire_dead_identities(runtime, shared);
    retire_dead_brands(runtime, shared);
    let mut sends = Vec::new();
    let mut reads = Vec::new();
    {
        let mut state = shared.borrow_mut();
        for (&id, socket) in &mut state.modules.udp.endpoints {
            if let Some((token, size, result)) = socket.io.poll_send() {
                sends.push((token, size, result));
            }
            if let Some(handle) = socket.reader {
                match socket.io.receive() {
                    Ok(Some((bytes, address))) => reads.push((id, handle, Ok((bytes, address)))),
                    Ok(None) => {}
                    Err(error) => {
                        socket.io.recv_stop();
                        reads.push((id, handle, Err(error)));
                    }
                }
            }
        }
    }
    let progressed = !sends.is_empty() || !reads.is_empty();
    for (token, size, result) in sends {
        queued_send(runtime, shared, token, size, send_status(result))?;
    }
    for (id, handle, result) in reads {
        deliver_read(runtime, shared, id, handle, result)?;
    }
    Ok(progressed)
}
pub(crate) fn queue_close(
    runtime: &mut Runtime<NodeHost>,
    shared: &Rc<RefCell<SharedNodeState>>,
    id: u64,
) -> Result<bool, String> {
    let Some(Closed::WaitingNativeClose { handle, pending }) =
        shared.borrow_mut().modules.udp.closed.remove(&id)
    else {
        return Ok(false);
    };
    for pending in pending {
        queued_send(
            runtime,
            shared,
            pending.token,
            pending.bytes.len(),
            -libc::ECANCELED,
        )?;
    }
    let Some(receiver) = handle else {
        super::async_hooks_shared_vm::complete_runtime_context(runtime, id);
        return Ok(true);
    };
    queue_handle_close(runtime, shared, id, receiver)?;
    Ok(true)
}

fn queue_handle_close(
    runtime: &mut Runtime<NodeHost>,
    shared: &Rc<RefCell<SharedNodeState>>,
    id: u64,
    receiver: RootId,
) -> Result<(), String> {
    let mut state = shared.borrow_mut();
    state.modules.udp.closed.insert(id, Closed::Dispatching);
    let resource = copy_root(runtime, receiver)?;
    let symbol = state
        .net
        .handle_onclose_symbol
        .ok_or("UDP shared close symbol missing")?;
    drop(state);
    let optional_callback = Some(copy_root(runtime, symbol)?);
    let callback = runtime.root(Value::UNDEFINED);
    shared.borrow_mut().scheduler.queue_shared_next_tick(
        super::shared_event_loop::SharedCallback {
            execution: Some(super::shared_event_loop::CallbackExecution {
                id,
                resource,
                lifetime: super::shared_event_loop::CallbackLifetime::Operation,
                optional_callback,
            }),
            callback,
            receiver,
            args: vec![],
        },
    );
    Ok(())
}

pub(crate) fn buffer_size(
    c: &mut Context<'_>,
    r: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = id(c, r)?;
    let missing = c.undefined();
    let size = uint32_value(c, args.first().copied().unwrap_or(missing))?;
    let recv = c.truthy_rooted(args.get(1).copied().unwrap_or(missing))?;
    let shared = node_state(c);
    let result = if size > i32::MAX as u32 {
        Err(std::io::Error::from_raw_os_error(libc::EINVAL))
    } else {
        shared
            .borrow()
            .modules
            .udp
            .endpoints
            .get(&id)
            .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))
            .and_then(|socket| socket.io.buffer_size(size, recv))
    };
    match result {
        Ok(size) => Ok(c.number(size as f64)),
        Err(error) => {
            let ctx = args
                .get(BUFFER_CONTEXT_ARGUMENT)
                .copied()
                .unwrap_or(missing);
            report_buffer_size_error(c, ctx, missing, error, recv)
        }
    }
}

/// Writes errno, code, message and syscall onto the caller's context object.
fn report_buffer_size_error(
    c: &mut Context<'_>,
    ctx: RootId,
    missing: RootId,
    error: std::io::Error,
    recv: bool,
) -> Result<RootId, RootedError> {
    let errno = -error.raw_os_error().unwrap_or(libc::EIO);
    let number = c.number(errno as f64);
    install_members(
        c,
        ctx,
        &[Member::Data(Key::Name("errno"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[number],
    )?;
    let code = c.string_rooted(&super::util_system_error_shared_vm::system_error_name(
        errno as f64,
    ));
    install_members(
        c,
        ctx,
        &[Member::Data(Key::Name("code"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[code],
    )?;
    let message = super::util_system_error_shared_vm::error_message(c, missing, &[number])?;
    install_members(
        c,
        ctx,
        &[Member::Data(Key::Name("message"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[message],
    )?;
    let syscall = c.string_rooted(if recv {
        "uv_recv_buffer_size"
    } else {
        "uv_send_buffer_size"
    });
    install_members(
        c,
        ctx,
        &[Member::Data(Key::Name("syscall"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[syscall],
    )?;
    Ok(c.undefined())
}

crate::host::startup_snapshot::snap_empty!(State { identities, send_brands, endpoints, closed } "a UDP socket");
