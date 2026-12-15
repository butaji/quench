//! Completion and teardown: closing a wrapper, delivering callbacks, and the root
//! bookkeeping shared by every queued operation.

use super::*;

pub(crate) fn close(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let id = id(c, receiver)?;
    let shared = node_state(c);
    if !shared.borrow().modules.udp.endpoints.contains_key(&id) {
        return Ok(c.undefined());
    }
    let key = crate::modules::net_reference_shared_vm::onclose_symbol(c)?;
    if let Some(callback) = args.first() {
        if c.is_callable_rooted(*callback)? {
            c.set_property_rooted(receiver, key, *callback, receiver)?;
        }
    }
    let mut socket = shared
        .borrow_mut()
        .modules
        .udp
        .endpoints
        .remove(&id)
        .expect("first close owns endpoint");
    let referenced = socket.io.referenced.has_ref();
    let pending = std::mem::take(&mut socket.io.pending);
    if let Some(reader) = socket.reader {
        c.release_root(reader);
    }
    shared.borrow_mut().modules.udp.closed.insert(
        id,
        Closed::WaitingNativeClose {
            handle: Some(socket.owner),
            pending,
        },
    );
    crate::modules::net_shared_vm::request_udp_close(&mut shared.borrow_mut().tcp, id, referenced);
    Ok(c.undefined())
}

pub(crate) fn deliver_send(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let callback = get(c, receiver, "oncomplete")?;
    c.call_rooted(callback, receiver, args)
}

pub(super) fn copy_root(runtime: &mut Runtime<NodeHost>, root: RootId) -> Result<RootId, String> {
    let value = runtime
        .rooted_value(root)
        .ok_or("expired native UDP root")?;
    Ok(runtime.root(value))
}
/// Drops the wrappers whose guest objects the collector released, with their native ownership.
pub(super) fn retire_dead_identities(
    runtime: &mut Runtime<NodeHost>,
    shared: &Rc<RefCell<SharedNodeState>>,
) {
    let identities = std::mem::take(&mut shared.borrow_mut().modules.udp.identities);
    let mut live = Vec::new();
    for (weak, id) in identities {
        if runtime.host_weak_root_is_live(weak) {
            live.push((weak, id));
        } else {
            runtime.release_host_weak_root(weak);
            let socket = shared.borrow_mut().modules.udp.endpoints.remove(&id);
            if let Some(mut socket) = socket {
                debug_assert!(
                    socket.reader.is_none() && socket.io.pending.is_empty(),
                    "active UDP ownership must retain its guest wrapper"
                );
                let referenced = socket.io.referenced.has_ref();
                shared.borrow_mut().modules.udp.closed.insert(
                    id,
                    Closed::WaitingNativeClose {
                        handle: None,
                        pending: std::mem::take(&mut socket.io.pending),
                    },
                );
                crate::modules::net_shared_vm::request_udp_close(
                    &mut shared.borrow_mut().tcp,
                    id,
                    referenced,
                );
            }
        }
    }
    shared.borrow_mut().modules.udp.identities = live;
}

/// Drops the SendWrap brands whose guest objects the collector released.
pub(super) fn retire_dead_brands(
    runtime: &mut Runtime<NodeHost>,
    shared: &Rc<RefCell<SharedNodeState>>,
) {
    let brands = std::mem::take(&mut shared.borrow_mut().modules.udp.send_brands);
    let mut live = Vec::new();
    for brand in brands {
        if runtime.host_weak_root_is_live(brand.weak) {
            live.push(brand);
        } else {
            runtime.release_host_weak_root(brand.weak);
        }
    }
    shared.borrow_mut().modules.udp.send_brands = live;
}

/// Delivers one observed native read: a message to `onmessage`, or the error that stopped it.
pub(super) fn deliver_read(
    runtime: &mut Runtime<NodeHost>,
    shared: &Rc<RefCell<SharedNodeState>>,
    id: u64,
    handle: RootId,
    result: std::io::Result<(Vec<u8>, SocketAddr)>,
) -> Result<(), String> {
    let receiver = copy_root(runtime, handle)?;
    let resource = copy_root(runtime, handle)?;
    let callback = runtime
        .host_function(crate::host::shared_vm::operation!("udpDeliverMessage"))
        .map_err(|e| e.to_string())?;
    let args = match result {
        Ok((bytes, address)) => vec![
            runtime.root(Value::number(bytes.len() as f64)),
            runtime.string_rooted(&bytes.iter().map(|b| char::from(*b)).collect::<String>()),
            runtime.string_rooted(&crate::modules::udp_transport::display_ip(address)),
            runtime.root(Value::number(f64::from(address.port()))),
            runtime.string_rooted(if address.is_ipv4() { "IPv4" } else { "IPv6" }),
        ],
        Err(error) => vec![runtime.root(Value::number(-f64::from(
            error.raw_os_error().unwrap_or(libc::EIO),
        )))],
    };
    shared.borrow_mut().scheduler.queue_shared_next_tick(
        crate::modules::shared_event_loop::SharedCallback {
            execution: Some(crate::modules::shared_event_loop::CallbackExecution {
                id,
                resource,
                lifetime: crate::modules::shared_event_loop::CallbackLifetime::Resource,
                optional_callback: None,
            }),
            callback,
            receiver,
            args,
        },
    );
    Ok(())
}
