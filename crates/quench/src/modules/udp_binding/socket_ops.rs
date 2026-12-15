//! Socket addressing, queries and lifecycle controls that do not change ownership:
//! connect, names, receive control, queue sizes, disconnect and open.

use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::handle_state::RefState;

fn connect(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
    ipv6: bool,
) -> Result<RootId, RootedError> {
    let id = id(c, receiver)?;
    let Some(address) = address(c, args, ipv6)? else {
        return Ok(c.number(-f64::from(libc::EINVAL)));
    };
    let shared = node_state(c);
    let result = shared
        .borrow_mut()
        .modules
        .udp
        .endpoints
        .get_mut(&id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))
        .and_then(|s| s.io.connect(address));
    Ok(status(c, result))
}
pub(crate) fn connect4(
    c: &mut Context<'_>,
    r: RootId,
    a: &[RootId],
) -> Result<RootId, RootedError> {
    connect(c, r, a, false)
}
pub(crate) fn connect6(
    c: &mut Context<'_>,
    r: RootId,
    a: &[RootId],
) -> Result<RootId, RootedError> {
    connect(c, r, a, true)
}
fn name(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
    peer: bool,
) -> Result<RootId, RootedError> {
    let id = id(c, receiver)?;
    let shared = node_state(c);
    let result = shared
        .borrow()
        .modules
        .udp
        .endpoints
        .get(&id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))
        .and_then(|s| s.io.address(peer));
    match result {
        Ok(a) => {
            let out = args.first().copied().unwrap_or_else(|| c.undefined());
            let ip = c.string_rooted(&crate::modules::udp_transport::display_ip(a));
            install_members(
                c,
                out,
                &[Member::Data(Key::Name("address"), DataValue::Capture(0))],
                Attrs::ENUMERABLE,
                &[ip],
            )?;
            let family = c.string_rooted(if a.is_ipv4() { "IPv4" } else { "IPv6" });
            install_members(
                c,
                out,
                &[Member::Data(Key::Name("family"), DataValue::Capture(0))],
                Attrs::ENUMERABLE,
                &[family],
            )?;
            let port = c.number(f64::from(a.port()));
            install_members(
                c,
                out,
                &[Member::Data(Key::Name("port"), DataValue::Capture(0))],
                Attrs::ENUMERABLE,
                &[port],
            )?;
            Ok(c.number(0.0))
        }
        Err(e) => Ok(status(c, Err(e))),
    }
}
pub(crate) fn sock_name(
    c: &mut Context<'_>,
    r: RootId,
    a: &[RootId],
) -> Result<RootId, RootedError> {
    name(c, r, a, false)
}
pub(crate) fn peer_name(
    c: &mut Context<'_>,
    r: RootId,
    a: &[RootId],
) -> Result<RootId, RootedError> {
    name(c, r, a, true)
}
pub(crate) fn fd(c: &mut Context<'_>, r: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    let id = id(c, r)?;
    let shared = node_state(c);
    let fd = shared
        .borrow()
        .modules
        .udp
        .endpoints
        .get(&id)
        .map_or(-libc::EBADF, |s| s.io.fd());
    Ok(c.number(f64::from(fd)))
}
pub(crate) fn reference(
    c: &mut Context<'_>,
    r: RootId,
    referenced: bool,
) -> Result<RootId, RootedError> {
    let id = id(c, r)?;
    let shared = node_state(c);
    let mut state = shared.borrow_mut();
    if let Some(socket) = state.modules.udp.endpoints.get_mut(&id) {
        socket.io.referenced = RefState::from(referenced);
    } else {
        crate::modules::net_shared_vm::udp_close_reference(&mut state.tcp, id, referenced);
    }
    Ok(c.undefined())
}
pub(crate) fn has_ref(c: &mut Context<'_>, r: RootId) -> Result<RootId, RootedError> {
    let id = id(c, r)?;
    let shared = node_state(c);
    let state = shared.borrow();
    let referenced = state
        .modules
        .udp
        .endpoints
        .get(&id)
        .map(|s| s.io.referenced.has_ref())
        .or_else(|| crate::modules::net_shared_vm::udp_close_has_ref(&state.tcp, id))
        .unwrap_or(false);
    Ok(c.boolean(referenced))
}
pub(crate) fn recv_start(
    c: &mut Context<'_>,
    r: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let id = id(c, r)?;
    let shared = node_state(c);
    let result = shared
        .borrow_mut()
        .modules
        .udp
        .endpoints
        .get_mut(&id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))
        .and_then(|s| s.io.recv_start());
    if result.is_ok() && shared.borrow().modules.udp.endpoints[&id].reader.is_none() {
        let root = c.retain(r)?;
        shared
            .borrow_mut()
            .modules
            .udp
            .endpoints
            .get_mut(&id)
            .expect("started native receive")
            .reader = Some(root);
    }
    Ok(status(c, result))
}
pub(crate) fn recv_stop(
    c: &mut Context<'_>,
    r: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let id = id(c, r)?;
    let shared = node_state(c);
    let root = if let Some(s) = shared.borrow_mut().modules.udp.endpoints.get_mut(&id) {
        s.io.recv_stop();
        s.reader.take()
    } else {
        return Ok(c.number(-f64::from(libc::EBADF)));
    };
    if let Some(root) = root {
        c.release_root(root);
    }
    Ok(c.number(0.0))
}
fn queue(c: &mut Context<'_>, r: RootId, size: bool) -> Result<RootId, RootedError> {
    let id = id(c, r)?;
    let shared = node_state(c);
    let state = shared.borrow();
    let Some(s) = state.modules.udp.endpoints.get(&id) else {
        return Ok(c.number(-f64::from(libc::EBADF)));
    };
    let value = if size {
        s.io.queue_size()
    } else {
        s.io.queue_count()
    };
    Ok(c.number(value as f64))
}
pub(crate) fn queue_size(
    c: &mut Context<'_>,
    r: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    queue(c, r, true)
}
pub(crate) fn queue_count(
    c: &mut Context<'_>,
    r: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    queue(c, r, false)
}

pub(crate) fn disconnect(
    c: &mut Context<'_>,
    r: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let id = id(c, r)?;
    let shared = node_state(c);
    let result = shared
        .borrow()
        .modules
        .udp
        .endpoints
        .get(&id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))
        .and_then(|socket| socket.io.disconnect());
    Ok(status(c, result))
}

pub(crate) fn open(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = id(c, receiver)?;
    let missing = c.undefined();
    let fd = uint32_value(c, args.first().copied().unwrap_or(missing))? as i32;
    let shared = node_state(c);
    let mut state = shared.borrow_mut();
    let result = open_endpoint(&mut state, id, fd);
    drop(state);
    Ok(status(c, result))
}

/// Opens the endpoint `id` on `fd`: refused while another endpoint on `fd` is active, sharing the
/// descriptor of an idle endpoint on `fd` when there is one.
fn open_endpoint(
    state: &mut crate::host::SharedNodeState,
    id: u64,
    fd: i32,
) -> std::io::Result<()> {
    let mut duplicate = None;
    let mut active = false;
    for (owner_id, socket) in &state.modules.udp.endpoints {
        if *owner_id != id && socket.io.fd() == fd {
            if socket.io.receiving || !socket.io.pending.is_empty() {
                active = true;
                break;
            }
            duplicate = socket.io.descriptor();
        }
    }
    if active {
        Err(std::io::Error::from_raw_os_error(libc::EEXIST))
    } else {
        state
            .modules
            .udp
            .endpoints
            .get_mut(&id)
            .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))
            .and_then(|socket| {
                if let Some(owner) = duplicate {
                    socket.io.adopt(owner)
                } else {
                    socket.io.open(fd)
                }
            })
    }
}
