//! Connect, shutdown and write-request lifecycle: the request resources a native stream
//! submits, their parent and lease, and their retirement.

use super::*;

pub(crate) fn connect_wrap(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    register_request(c, receiver, RequestKind::Connect)
}
pub(crate) fn shutdown_wrap(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    register_request(c, receiver, RequestKind::Shutdown)
}
pub(super) fn active_parent(c: &mut Context<'_>, handle: RootId) -> Result<Resource, RootedError> {
    match crate::modules::native_async_wrap::view(c, handle)? {
        View::Active(resource) => Ok(resource),
        View::NotNative
        | View::Detached => {
            let error = c.type_error_rooted("Native stream has no active AsyncWrap resource")?;
            Err(c.throw(error))
        }
    }
}

pub(super) fn retain_request(
    c: &mut Context<'_>,
    handle: RootId,
    request: RootId,
    kind: RequestKind,
) -> Result<(RootId, RootId), RootedError> {
    if !request_has_kind(c, request, kind)? {
        let error = c.type_error_rooted("Invalid native stream request")?;
        return Err(c.throw(error));
    }
    let request = c.retain(request)?;
    let handle = c.retain(handle)?;
    Ok((request, handle))
}
fn finish_submission(
    c: &mut Context<'_>,
    socket: u64,
    request: RootId,
    handle: RootId,
    kind: RequestKind,
    result: std::io::Result<()>,
    lease: RequestLease,
) -> Result<RootId, RootedError> {
    let error = if let Err(error) = result {
        let retired = retire_unqueued_request(c, lease);
        c.release_root(request);
        c.release_root(handle);
        retired?;
        -error.raw_os_error().unwrap_or(libc::EIO)
    } else {
        node_state(c)
            .borrow_mut()
            .native
            .stream
            .requests
            .push_back((
                request,
                PendingRequest {
                    socket,
                    handle,
                    kind,
                    lease,
                },
            ));
        0
    };
    Ok(c.number(f64::from(error)))
}
/// The argument position of a `connect` call's port, after the request and the IP.
const PORT_ARGUMENT: usize = 2;

/// The socket address a `connect` call names: an IP of the requested family and an integral
/// port in range. `None` for any other target, which fails with `EINVAL` before submission.
fn connect_address(
    c: &mut Context<'_>,
    args: &[RootId],
    ipv6: bool,
) -> Result<Option<std::net::SocketAddr>, RootedError> {
    let input = args.get(1).copied().unwrap_or_else(|| c.undefined());
    let text = c.to_string(input)?;
    let ip = match text.parse::<std::net::IpAddr>() {
        Ok(ip) if ip.is_ipv6() == ipv6 => ip,
        _ => return Ok(None),
    };
    let input = args
        .get(PORT_ARGUMENT)
        .copied()
        .unwrap_or_else(|| c.undefined());
    let port = c.to_number(input)?;
    if !port.is_finite() || port.fract() != 0.0 || !(0.0..=f64::from(u16::MAX)).contains(&port) {
        return Ok(None);
    }
    Ok(Some(std::net::SocketAddr::new(ip, port as u16)))
}

fn connect(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
    ipv6: bool,
) -> Result<RootId, RootedError> {
    let socket = crate::modules::net_reference_shared_vm::handle_id(c, receiver)?;
    let request = args.first().copied().unwrap_or_else(|| c.undefined());
    let Some(address) = connect_address(c, args, ipv6)? else {
        return Ok(c.number(-f64::from(libc::EINVAL)));
    };
    let parent = active_parent(c, receiver)?;
    let (request, handle) = retain_request(c, receiver, request, RequestKind::Connect)?;
    let lease = match activate_request(c, request, RequestKind::Connect, parent) {
        Ok(lease) => lease,
        Err(error) => {
            c.release_root(request);
            c.release_root(handle);
            return Err(error);
        }
    };
    let shared = node_state(c);
    let result = net::native_tcp_connect(&mut shared.borrow_mut().tcp, socket, request, address);
    finish_submission(
        c,
        socket,
        request,
        handle,
        RequestKind::Connect,
        result,
        lease,
    )
}
pub(crate) fn connect4(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    connect(c, receiver, args, false)
}
pub(crate) fn connect6(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    connect(c, receiver, args, true)
}
pub(crate) fn shutdown(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = crate::modules::net_reference_shared_vm::handle_id(c, receiver)?;
    let request = args.first().copied().unwrap_or_else(|| c.undefined());
    let parent = active_parent(c, receiver)?;
    let (request, handle) = retain_request(c, receiver, request, RequestKind::Shutdown)?;
    let lease = match activate_request(c, request, RequestKind::Shutdown, parent) {
        Ok(lease) => lease,
        Err(error) => {
            c.release_root(request);
            c.release_root(handle);
            return Err(error);
        }
    };
    let shared = node_state(c);
    let result = net::native_shutdown_request(&mut shared.borrow_mut().tcp, socket, request);
    finish_submission(
        c,
        socket,
        request,
        handle,
        RequestKind::Shutdown,
        result,
        lease,
    )
}

pub(super) fn request_lease(
    c: &mut Context<'_>,
    request: RootId,
    kind: Option<RequestKind>,
) -> Result<Option<RequestLease>, RootedError> {
    let brands = node_state(c).borrow().native.stream.identities.clone();
    for brand in brands {
        if kind.is_some_and(|kind| kind != brand.kind) {
            continue;
        }
        if let Some(object) = c.resolve_host_weak_root(brand.weak) {
            if c.strict_equal_rooted(object, request)? {
                return Ok(Some(brand.lease));
            }
        }
    }
    Ok(None)
}
/// Call only after the native try-write frontier selected a real request, and
/// before dispatching its queued IO. Successful synchronous try-write allocates
/// no resource. Parent is the genuine stream's existing AsyncWrap resource.
pub(crate) fn activate_request(
    c: &mut Context<'_>,
    request: RootId,
    kind: RequestKind,
    parent: Resource,
) -> Result<RequestLease, RootedError> {
    let Some(lease) = request_lease(c, request, Some(kind))? else {
        let error = c.type_error_rooted("Invalid native stream request")?;
        return Err(c.throw(error));
    };
    if lease.resource().is_some() {
        let error = c.type_error_rooted("Native stream request already dispatched")?;
        return Err(c.throw(error));
    }
    let provider = match kind {
        RequestKind::Write => Provider::Write,
        RequestKind::Connect => Provider::TcpConnect,
        RequestKind::Shutdown => Provider::Shutdown,
    };
    let shared = node_state(c);
    let _scope =
        crate::modules::async_hooks_shared_vm::enter_default_trigger(&shared, parent.id as f64);
    let id = crate::modules::async_hooks_shared_vm::create_context(&shared);
    lease.0.set(Some(Resource { id, provider }));
    if let Err(error) =
        crate::modules::async_hooks_shared_vm::emit_init(c, request, provider.name(), id)
    {
        lease.0.set(None);
        // No native dispatch occurred; release the admitted store snapshot.
        let _ = crate::modules::async_hooks_shared_vm::complete_callback_context(c, id);
        return Err(error);
    }
    Ok(lease)
}
/// A dispatch error after real request initialization disposes the request
/// without invoking its callback; queued completion instead retires after hooks.
pub(crate) fn retire_unqueued_request(
    c: &mut Context<'_>,
    lease: RequestLease,
) -> Result<(), RootedError> {
    if let Some(resource) = lease.0.take() {
        crate::modules::async_hooks_shared_vm::complete_callback_context(c, resource.id)?;
    }
    Ok(())
}
