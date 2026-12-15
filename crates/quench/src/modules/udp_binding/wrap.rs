//! Native wrapper identity and construction: the identity lookup, the status and integer
//! coercions every socket method shares, the binding's wrapper constructors and the
//! method table that installs them on the native prototype.

use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

pub(crate) fn identity(c: &mut Context<'_>, receiver: RootId) -> Result<Option<u64>, RootedError> {
    let entries = node_state(c).borrow().modules.udp.identities.clone();
    crate::modules::js::weak_id(c, entries, receiver)
}
pub(super) fn id(c: &mut Context<'_>, r: RootId) -> Result<u64, RootedError> {
    if let Some(id) = identity(c, r)? {
        Ok(id)
    } else {
        let error = c.type_error_rooted("Illegal invocation")?;
        Err(c.throw(error))
    }
}
pub(super) fn status(c: &mut Context<'_>, result: std::io::Result<()>) -> RootId {
    c.number(
        result
            .err()
            .map_or(0, |e| -e.raw_os_error().unwrap_or(libc::EIO)) as f64,
    )
}
// V8 Uint32Value used by UDPWrap::DoBind/DoConnect: truncation modulo
// the uint32 domain, including NaN/infinity/function coercion to zero.
pub(super) fn uint32_value(c: &mut Context<'_>, value: RootId) -> Result<u32, RootedError> {
    Ok(quench_runtime::units::to_uint32(c.to_number(value)?))
}
pub(super) fn address(
    c: &mut Context<'_>,
    args: &[RootId],
    ipv6: bool,
) -> Result<Option<SocketAddr>, RootedError> {
    let input = args.first().copied().unwrap_or_else(|| c.undefined());
    let text = c.to_string(input)?;
    let input = args.get(1).copied().unwrap_or_else(|| c.undefined());
    let port = uint32_value(c, input)? as u16;
    Ok(crate::modules::udp_transport::numeric_address(&text, port, ipv6).ok())
}

pub(crate) fn construct(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::native_async_wrap::require_construct(c)?;
    let shared = node_state(c);
    let id = crate::modules::async_hooks_shared_vm::create_context(&shared);
    let weak = c.host_weak_root(receiver)?;
    let owner = c.retain(receiver)?;
    {
        let mut state = shared.borrow_mut();
        state.modules.udp.identities.push((weak, id));
        state.poll_on(
            crate::host::node_host::PollSlot::Udp,
            |runtime, _, shared| poll(runtime, shared),
        );
        state.modules.udp.endpoints.insert(
            id,
            Socket {
                owner,
                io: Endpoint::new(),
                reader: None,
            },
        );
    }
    crate::modules::async_hooks_shared_vm::emit_init(c, receiver, "UDPWRAP", id)?;
    Ok(receiver)
}
pub(crate) fn send_wrap(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::native_async_wrap::require_construct(c)?;
    let weak = c.host_weak_root(receiver)?;
    node_state(c)
        .borrow_mut()
        .modules
        .udp
        .send_brands
        .push(SendBrand {
            weak,
            resource: Rc::new(Cell::new(None)),
        });
    Ok(receiver)
}

/// The socket methods of the native prototype, each bound to its native operation.
pub(super) fn install_socket_methods(
    c: &mut Context<'_>,
    prototype: RootId,
) -> Result<(), RootedError> {
    functions(
        c,
        prototype,
        &[
            ("open", marked_operation!("udpOpen")),
            ("bind", marked_operation!("udpBind")),
            ("bind6", marked_operation!("udpBind6")),
            ("connect", marked_operation!("udpConnect")),
            ("connect6", marked_operation!("udpConnect6")),
            ("recvStart", marked_operation!("udpRecvStart")),
            ("recvStop", marked_operation!("udpRecvStop")),
            ("send", marked_operation!("udpSend")),
            ("send6", marked_operation!("udpSend6")),
            ("getsockname", marked_operation!("udpSockName")),
            ("getpeername", marked_operation!("udpPeerName")),
            ("getSendQueueSize", marked_operation!("udpQueueSize")),
            ("getSendQueueCount", marked_operation!("udpQueueCount")),
            ("setBroadcast", marked_operation!("udpBroadcast")),
            ("setTTL", marked_operation!("udpTtl")),
            ("setMulticastTTL", marked_operation!("udpMulticastTtl")),
            (
                "setMulticastLoopback",
                marked_operation!("udpMulticastLoop"),
            ),
        ],
    )
}

/// The datagram and membership methods of the native prototype.
pub(super) fn install_datagram_methods(
    c: &mut Context<'_>,
    prototype: RootId,
) -> Result<(), RootedError> {
    functions(
        c,
        prototype,
        &[
            ("bufferSize", marked_operation!("udpBufferSize")),
            ("disconnect", marked_operation!("udpDisconnect")),
            (
                "setMulticastInterface",
                marked_operation!("udpMulticastInterface"),
            ),
            ("addMembership", marked_operation!("udpJoinMembership")),
            ("dropMembership", marked_operation!("udpLeaveMembership")),
            (
                "addSourceSpecificMembership",
                marked_operation!("udpJoinSourceMembership"),
            ),
            (
                "dropSourceSpecificMembership",
                marked_operation!("udpLeaveSourceMembership"),
            ),
        ],
    )
}

/// The `fd` accessor of the native prototype, reading the endpoint's descriptor.
pub(super) fn install_fd_accessor(
    c: &mut Context<'_>,
    prototype: RootId,
) -> Result<(), RootedError> {
    let getter = c.host_function(crate::host::shared_vm::operation!("udpFd"))?;
    let descriptor = c.null_object_rooted()?;
    install_members(
        c,
        descriptor,
        &[Member::Data(Key::Name("get"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[getter],
    )?;
    let yes = c.boolean(true);
    install_members(
        c,
        descriptor,
        &[Member::Data(Key::Name("enumerable"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[yes],
    )?;
    let key = c.string_rooted("fd");
    c.define_property_descriptor_rooted(prototype, key, descriptor)?;
    Ok(())
}

/// The `SendWrap` class, inheriting the native async wrap prototype.
pub(super) fn install_send_wrap(c: &mut Context<'_>, binding: RootId) -> Result<(), RootedError> {
    let send = c.host_constructor_named(
        crate::host::shared_vm::operation!("udpSendWrap"),
        "SendWrap",
    )?;
    let send_prototype = get(c, send, "prototype")?;
    let async_prototype = crate::modules::native_async_wrap::prototype(c)?;
    c.set_prototype_rooted(send_prototype, async_prototype)?;
    install_members(
        c,
        binding,
        &[Member::Data(Key::Name("SendWrap"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[send],
    )?;
    Ok(())
}

/// The `UV_UDP_*` flags exported as `binding.constants`.
pub(super) fn install_constants(c: &mut Context<'_>, binding: RootId) -> Result<(), RootedError> {
    let constants = c.object_rooted()?;
    for (name, value) in [
        ("UV_UDP_IPV6ONLY", crate::modules::udp_transport::IPV6_ONLY),
        (
            "UV_UDP_REUSEADDR",
            crate::modules::udp_transport::REUSE_ADDR,
        ),
        (
            "UV_UDP_REUSEPORT",
            crate::modules::udp_transport::REUSE_PORT,
        ),
    ] {
        let v = c.number(f64::from(value));
        let install_key = c.string_rooted(name);
        install_members(
            c,
            constants,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[v],
        )?;
    }
    install_members(
        c,
        binding,
        &[Member::Data(Key::Name("constants"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[constants],
    )?;
    Ok(())
}
