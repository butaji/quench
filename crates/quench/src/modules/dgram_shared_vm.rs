//! `dgram` (lib/dgram.js) over `udp_wrap`'s UDP handles: a Socket is an EventEmitter whose
//! private state names its handle and its bind and connect phases. Sends and connects made
//! before the socket is bound wait in its queue until it is listening.

#[path = "dgram_shared_vm/bind.rs"]
mod bind;
#[path = "dgram_shared_vm/buffers.rs"]
mod buffers;
#[path = "dgram_shared_vm/connect.rs"]
mod connect;
#[path = "dgram_shared_vm/lifecycle.rs"]
mod lifecycle;
#[path = "dgram_shared_vm/listening.rs"]
mod listening;
#[path = "dgram_shared_vm/options.rs"]
mod options;
#[path = "dgram_shared_vm/send.rs"]
mod send;
#[path = "dgram_shared_vm/setup.rs"]
mod setup;
#[path = "dgram_shared_vm/socket.rs"]
mod socket;

use crate::modules::js::node_state;
use crate::modules::js::{
    arg, call_method, captures, emit, get, is_nullish, is_undefined, methods, number_option, put,
    Context, Outcome,
};
use quench_runtime::{RootId, RootedError};

use bind::bind_implicitly;
pub(crate) use bind::{after_bind_lookup, bind, bind_listening, bind_remove};
use buffers::{buffer_class, buffer_list, slice_buffer, BUFFER_TYPES};
pub(crate) use connect::{
    after_connect_lookup, connect, connect_failed, connect_now, disconnect, emit_event,
};
pub(crate) use lifecycle::{async_dispose, close, close_on_abort, health_check, queued_close};
use listening::{enqueue, start_listening};
pub(crate) use listening::{listen_error, listen_success, on_error, on_message};
use options::buffer_size;
pub(crate) use options::{
    add_membership, add_source_membership, address, drop_membership, drop_source_membership,
    get_recv_buffer_size, get_send_buffer_size, get_send_queue_count, get_send_queue_size,
    reference_method, remote_address, set_broadcast, set_multicast_interface,
    set_multicast_loopback, set_multicast_ttl, set_recv_buffer_size, set_send_buffer_size, set_ttl,
    unreference_method,
};
pub(crate) use send::{after_send, after_send_lookup, emit_error, queued_send, send, send_to};
use setup::build;
pub(crate) use setup::{internal_module, module};
pub(crate) use socket::{create_socket, handle_lookup, socket_construct};

/// A socket's bind phase.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BindState {
    Unbound,
    Binding,
    Bound,
}

/// A socket's connect phase.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ConnectState {
    Disconnected,
    Connecting,
    Connected,
}

/// The phases a state field records, by their position.
trait Phase: Copy + PartialEq + 'static {
    const ALL: &'static [Self];
    const FIELD: &'static str;
}

impl Phase for BindState {
    const ALL: &'static [Self] = &[Self::Unbound, Self::Binding, Self::Bound];
    const FIELD: &'static str = "bindState";
}

impl Phase for ConnectState {
    const ALL: &'static [Self] = &[Self::Disconnected, Self::Connecting, Self::Connected];
    const FIELD: &'static str = "connectState";
}

/// The socket types and the handle methods each selects.
const TYPES: [(&str, Family); 2] = [("udp4", Family::V4), ("udp6", Family::V6)];

#[derive(Clone, Copy)]
enum Family {
    V4,
    V6,
}

impl Family {
    /// `(bind, connect, send)` of the handle prototype.
    fn methods(self) -> [&'static str; 3] {
        match self {
            Self::V4 => ["bind", "connect", "send"],
            Self::V6 => ["bind6", "connect6", "send6"],
        }
    }
    fn number(self) -> f64 {
        f64::from(match self {
            Self::V4 => super::net_config::IPV4_FAMILY,
            Self::V6 => super::net_config::IPV6_FAMILY,
        })
    }
    /// The address `lookup` resolves when none is given.
    fn loopback(self) -> &'static str {
        match self {
            Self::V4 => "127.0.0.1",
            Self::V6 => "::1",
        }
    }
    /// The address `bind` listens on when none is given.
    fn any(self) -> &'static str {
        match self {
            Self::V4 => "0.0.0.0",
            Self::V6 => "::",
        }
    }
}

/// `udp_wrap` flags for the reuse and IPv6-only options.
const FLAG_OPTIONS: [(&str, &str); 3] = [
    ("reuseAddr", "UV_UDP_REUSEADDR"),
    ("ipv6Only", "UV_UDP_IPV6ONLY"),
    ("reusePort", "UV_UDP_REUSEPORT"),
];

pub(crate) const MAX_PORT: f64 = u16::MAX as f64;

/// The `net.BlockList`s a socket filters its peers through.
#[derive(Clone, Copy)]
enum BlockListOption {
    /// Destinations `connect` and `send` refuse with ERR_IP_BLOCKED.
    Send,
    /// Sources whose datagrams are dropped.
    Receive,
}

impl BlockListOption {
    const ALL: [Self; 2] = [Self::Receive, Self::Send];
    fn name(self) -> &'static str {
        match self {
            Self::Send => "sendBlockList",
            Self::Receive => "receiveBlockList",
        }
    }
}

/// Options `validateUint32` checks when they are truthy.
const BUFFER_SIZE_OPTIONS: [&str; 2] = ["recvBufferSize", "sendBufferSize"];

fn closure(
    c: &mut Context<'_>,
    operation: quench_runtime::HostFunctionId,
    captures: &[RootId],
) -> Outcome {
    let data = c.array_rooted(captures)?;
    c.host_function_with_data(operation, data)
}

/// The first `N` arguments, `undefined` where absent.
fn args_of<const N: usize>(c: &mut Context<'_>, args: &[RootId]) -> [RootId; N] {
    std::array::from_fn(|index| arg(c, args, index))
}

fn next_tick(c: &mut Context<'_>, callback: RootId, args: &[RootId]) -> Result<(), RootedError> {
    super::stream_shared_vm::next_tick(c, callback, args)
}

/// Node's `ErrnoException(err, syscall)`.
fn errno_exception(c: &mut Context<'_>, status: RootId, syscall: &str) -> Outcome {
    let syscall = c.string_rooted(syscall);
    let undefined = c.undefined();
    super::util_module_shared_vm::errno_exception(c, undefined, &[status, syscall])
}

/// Node's `ExceptionWithHostPort(err, syscall, address, port)`.
fn host_port_exception(
    c: &mut Context<'_>,
    status: RootId,
    syscall: &str,
    address: RootId,
    port: RootId,
) -> Outcome {
    let syscall = c.string_rooted(syscall);
    let undefined = c.undefined();
    super::util_module_shared_vm::exception_with_host_port(
        c,
        undefined,
        &[status, syscall, address, port],
    )
}

/// Throw `ErrnoException(status, syscall)` for a failed handle call.
fn check(c: &mut Context<'_>, status: RootId, syscall: &str) -> Result<(), RootedError> {
    if c.truthy_rooted(status)? {
        let error = errno_exception(c, status, syscall)?;
        return Err(c.throw(error));
    }
    Ok(())
}

/// The module's fixed members.
struct Intrinsics {
    state_slot: RootId,
    owner: RootId,
    binding: RootId,
    socket: RootId,
}

fn intrinsics(c: &mut Context<'_>) -> Result<Intrinsics, RootedError> {
    let holder =
        crate::host::shared_vm::commonjs::cached_native_binding(c, "\0dgram:intrinsics", build)?;
    Ok(Intrinsics {
        state_slot: get(c, holder, "stateSlot")?,
        owner: get(c, holder, "owner")?,
        binding: get(c, holder, "binding")?,
        socket: get(c, holder, "Socket")?,
    })
}

fn state(c: &mut Context<'_>, socket: RootId) -> Outcome {
    let slot = intrinsics(c)?.state_slot;
    let state = c.get_property_rooted(socket, slot)?;
    if is_undefined(c, state) {
        let error = c.type_error_rooted("Illegal invocation")?;
        return Err(c.throw(error));
    }
    Ok(state)
}

fn phase<P: Phase>(c: &mut Context<'_>, state: RootId) -> Result<P, RootedError> {
    let value = get(c, state, P::FIELD)?;
    let index = number_option(c, value).unwrap_or(0.0) as usize;
    Ok(P::ALL.get(index).copied().unwrap_or(P::ALL[0]))
}

fn set_phase<P: Phase>(c: &mut Context<'_>, state: RootId, phase: P) -> Result<(), RootedError> {
    let index = P::ALL
        .iter()
        .position(|candidate| *candidate == phase)
        .expect("listed phase");
    let value = c.number(index as f64);
    put(c, state, P::FIELD, value)
}

fn handle(c: &mut Context<'_>, state: RootId) -> Outcome {
    get(c, state, "handle")
}

/// `healthCheck`: the socket's handle, or ERR_SOCKET_DGRAM_NOT_RUNNING once closed.
fn running_handle(c: &mut Context<'_>, socket: RootId) -> Outcome {
    let state = state(c, socket)?;
    let handle = handle(c, state)?;
    if is_nullish(c, handle) {
        return Err(super::node_errors_shared_vm::throw_coded_error(
            c,
            crate::modules::codes::SOCKET_DGRAM_NOT_RUNNING,
            "Not running",
        ));
    }
    Ok(handle)
}

/// Whether the socket's `option` list blocks `ip`, in `family` (`ipv4`/`ipv6`) or the
/// family `isIP` reads from it.
fn blocked(
    c: &mut Context<'_>,
    state: RootId,
    option: BlockListOption,
    ip: RootId,
    family: Option<String>,
) -> Result<bool, RootedError> {
    let list = get(c, state, option.name())?;
    if !c.truthy_rooted(list)? {
        return Ok(false);
    }
    let family = match family {
        Some(family) => family,
        None => {
            let net = crate::host::shared_vm::commonjs::net_module(c)?;
            let version = call_method(c, net, "isIP", &[ip])?;
            format!("ipv{}", c.to_string(version)?)
        }
    };
    let family = c.string_rooted(&family);
    let verdict = call_method(c, list, "check", &[ip, family])?;
    c.truthy_rooted(verdict)
}

fn ip_blocked(c: &mut Context<'_>, ip: RootId) -> Outcome {
    let ip = c.to_string(ip)?;
    super::net_block_list::ip_blocked(c, &ip)
}

/// Node's `validatePort(port, label, allowZero)`: the port as a number, or the RangeError
/// naming `label` when it is not an integer in range.
pub(crate) fn checked_port(
    c: &mut Context<'_>,
    port: RootId,
    label: &str,
    allow_zero: bool,
) -> Result<f64, RootedError> {
    let candidate = match number_option(c, port) {
        Some(value) => Some(value),
        None => match c.string_text(port)? {
            Some(text) if !text.trim().is_empty() => Some(c.to_number(port)?),
            _ => None,
        },
    };
    match candidate {
        Some(value)
            if value.fract() == 0.0
                && (0.0..=MAX_PORT).contains(&value)
                && (allow_zero || value != 0.0) =>
        {
            Ok(value)
        }
        _ => {
            let received = super::util_shared_vm::argument_type_description(c, port)?;
            let relation = if allow_zero { ">=" } else { ">" };
            let limit = u32::from(u16::MAX) + 1;
            let error = c.range_error_rooted(&format!(
                "{label} should be {relation} 0 and < {limit}. Received {received}."
            ))?;
            super::node_errors_shared_vm::decorate_range_error(
                c,
                error,
                crate::modules::codes::SOCKET_BAD_PORT,
            )?;
            Err(c.throw(error))
        }
    }
}

/// A datagram port argument as a number value; see `checked_port`.
fn validate_port(
    c: &mut Context<'_>,
    port: RootId,
    allow_zero: bool,
) -> Result<RootId, RootedError> {
    let value = checked_port(c, port, "Port", allow_zero)?;
    Ok(c.number(value))
}
