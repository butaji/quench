//! Socket options, multicast membership and the multicast interface of a UDP wrapper.

use super::*;

fn option(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
    kind: crate::modules::udp_transport::SocketOption,
) -> Result<RootId, RootedError> {
    let id = id(c, receiver)?;
    let missing = c.undefined();
    let value = uint32_value(c, args.first().copied().unwrap_or(missing))? as i32;
    let shared = node_state(c);
    let result = shared
        .borrow()
        .modules
        .udp
        .endpoints
        .get(&id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))
        .and_then(|socket| socket.io.set_option(kind, value));
    Ok(status(c, result, libc::EIO))
}
pub(crate) fn broadcast(
    c: &mut Context<'_>,
    r: RootId,
    a: &[RootId],
) -> Result<RootId, RootedError> {
    option(
        c,
        r,
        a,
        crate::modules::udp_transport::SocketOption::Broadcast,
    )
}
pub(crate) fn ttl(c: &mut Context<'_>, r: RootId, a: &[RootId]) -> Result<RootId, RootedError> {
    option(c, r, a, crate::modules::udp_transport::SocketOption::Ttl)
}
pub(crate) fn multicast_ttl(
    c: &mut Context<'_>,
    r: RootId,
    a: &[RootId],
) -> Result<RootId, RootedError> {
    option(
        c,
        r,
        a,
        crate::modules::udp_transport::SocketOption::MulticastTtl,
    )
}
pub(crate) fn multicast_loop(
    c: &mut Context<'_>,
    r: RootId,
    a: &[RootId],
) -> Result<RootId, RootedError> {
    option(
        c,
        r,
        a,
        crate::modules::udp_transport::SocketOption::MulticastLoop,
    )
}

fn membership(
    c: &mut Context<'_>,
    r: RootId,
    args: &[RootId],
    action: crate::modules::udp_transport::Membership,
    source_specific: bool,
) -> Result<RootId, RootedError> {
    let id = id(c, r)?;
    let missing = c.undefined();
    let source = if source_specific {
        Some(c.to_string(args.first().copied().unwrap_or(missing))?)
    } else {
        None
    };
    let group_index = usize::from(source_specific);
    let group = c.to_string(args.get(group_index).copied().unwrap_or(missing))?;
    let interface = c.string_text(args.get(group_index + 1).copied().unwrap_or(missing))?;
    let shared = node_state(c);
    let result = shared
        .borrow_mut()
        .modules
        .udp
        .endpoints
        .get_mut(&id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))
        .and_then(|socket| {
            socket
                .io
                .membership(&group, interface.as_deref(), source.as_deref(), action)
        });
    Ok(status(c, result, libc::EIO))
}
pub(crate) fn join_membership(
    c: &mut Context<'_>,
    r: RootId,
    a: &[RootId],
) -> Result<RootId, RootedError> {
    membership(
        c,
        r,
        a,
        crate::modules::udp_transport::Membership::Join,
        false,
    )
}
pub(crate) fn leave_membership(
    c: &mut Context<'_>,
    r: RootId,
    a: &[RootId],
) -> Result<RootId, RootedError> {
    membership(
        c,
        r,
        a,
        crate::modules::udp_transport::Membership::Leave,
        false,
    )
}
pub(crate) fn join_source_membership(
    c: &mut Context<'_>,
    r: RootId,
    a: &[RootId],
) -> Result<RootId, RootedError> {
    membership(
        c,
        r,
        a,
        crate::modules::udp_transport::Membership::Join,
        true,
    )
}
pub(crate) fn leave_source_membership(
    c: &mut Context<'_>,
    r: RootId,
    a: &[RootId],
) -> Result<RootId, RootedError> {
    membership(
        c,
        r,
        a,
        crate::modules::udp_transport::Membership::Leave,
        true,
    )
}
pub(crate) fn multicast_interface(
    c: &mut Context<'_>,
    r: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = id(c, r)?;
    let missing = c.undefined();
    let interface = c.string_text(args.first().copied().unwrap_or(missing))?;
    let shared = node_state(c);
    let result = shared
        .borrow()
        .modules
        .udp
        .endpoints
        .get(&id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))
        .and_then(|socket| socket.io.multicast_interface(interface.as_deref()));
    Ok(status(c, result, libc::EIO))
}
