//! The send path of a UDP wrapper: the SendWrap brand a request carries, the bytes its chunks
//! gather into, the mode it is submitted in, and the async admission of a queued send.

use super::*;

/// The resource slot of the SendWrap brand `request` is, when it is one.
pub(super) fn find_send_brand(
    c: &mut Context<'_>,
    request: RootId,
) -> Result<Option<Rc<Cell<Option<u64>>>>, RootedError> {
    let brands = node_state(c).borrow().modules.udp.send_brands.clone();
    for brand in brands {
        if let Some(value) = c.resolve_host_weak_root(brand.weak) {
            if c.strict_equal_rooted(request, value)? {
                return Ok(Some(brand.resource));
            }
        }
    }
    Ok(None)
}

/// The bytes of the first `count` entries of a send's chunk array, each a native byte view.
pub(super) fn gather_chunks(
    c: &mut Context<'_>,
    chunks: RootId,
    count: usize,
) -> Result<Vec<u8>, RootedError> {
    let mut roots = Vec::with_capacity(count);
    for index in 0..count {
        let key = c.string_rooted(&index.to_string());
        roots.push(c.get_property_rooted(chunks, key)?);
    }
    let mut bytes = Vec::new();
    for root in roots {
        let chunk = c
            .view_bytes_rooted(root)
            .ok_or_else(|| RootedError::host("send requires native byte views"))?;
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Queued when the test switch asks for it, otherwise tried synchronously first.
pub(super) fn send_mode(shared: &Rc<RefCell<SharedNodeState>>) -> SendMode {
    if shared
        .borrow()
        .exec_argv
        .iter()
        .any(|arg| arg == "--test-udp-no-try-send")
    {
        SendMode::Queue
    } else {
        SendMode::Try
    }
}

/// Creates and initializes the async context of an admitted send, under the socket's trigger.
pub(super) fn admit_async_send(
    c: &mut Context<'_>,
    shared: &Rc<RefCell<SharedNodeState>>,
    id: u64,
    request: RootId,
) -> Result<(), RootedError> {
    let _scope = crate::modules::async_hooks_shared_vm::enter_default_trigger(shared, id as f64);
    let async_id = crate::modules::async_hooks_shared_vm::create_context(shared);
    shared
        .borrow_mut()
        .modules
        .udp
        .endpoints
        .get_mut(&id)
        .expect("queued native send")
        .io
        .pending
        .back_mut()
        .expect("queued datagram")
        .token
        .resource
        .set(Some(async_id));
    crate::modules::async_hooks_shared_vm::emit_init(c, request, "UDPSENDWRAP", async_id)?;
    Ok(())
}
