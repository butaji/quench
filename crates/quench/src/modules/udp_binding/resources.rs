//! Resource ownership views: which native wrapper or SendWrap a guest object is, and the
//! descriptor transfers that cross IPC.

use super::*;

/// Query authoritative wrapper and admitted-operation ownership, never guest fields.
pub(crate) fn resource_view(
    c: &mut Context<'_>,
    receiver: RootId,
) -> Result<crate::modules::native_async_wrap::View, RootedError> {
    use crate::modules::native_async_wrap::{Provider, Resource, View};
    let shared = node_state(c);
    if let Some(id) = identity(c, receiver)? {
        let state = shared.borrow();
        return Ok(
            if state.modules.udp.endpoints.contains_key(&id)
                || state.modules.udp.closed.contains_key(&id)
            {
                View::Active(Resource {
                    id,
                    provider: Provider::Udp,
                })
            } else {
                View::Detached
            },
        );
    }
    let brands = shared.borrow().modules.udp.send_brands.clone();
    for brand in brands {
        if let Some(object) = c.resolve_host_weak_root(brand.weak) {
            if c.strict_equal_rooted(object, receiver)? {
                return Ok(match brand.resource.get() {
                    Some(id) => View::Active(Resource {
                        id,
                        provider: Provider::Send,
                    }),
                    None => View::Detached,
                });
            }
        }
    }
    Ok(View::NotNative)
}
pub(crate) fn detach_resource(shared: &Rc<RefCell<SharedNodeState>>, id: u64) {
    let mut state = shared.borrow_mut();
    state.modules.udp.closed.remove(&id);
    for brand in &state.modules.udp.send_brands {
        if brand.resource.get() == Some(id) {
            brand.resource.set(None);
        }
    }
}

/// Native IPC uses this branded authority, never a mutable guest `fd` property.
#[cfg(unix)]
pub(crate) fn duplicate_descriptor(
    c: &mut Context<'_>,
    handle: RootId,
) -> Result<std::os::fd::OwnedFd, RootedError> {
    let id = id(c, handle)?;
    let shared = node_state(c);
    let result = shared
        .borrow()
        .modules
        .udp
        .endpoints
        .get(&id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))
        .and_then(|socket| socket.io.duplicate_descriptor());
    result.map_err(|error| {
        RootedError::host(format!("IPC UDP descriptor duplication failed: {error}"))
    })
}

/// Construct a genuine native wrapper (including real init/ALS identity),
/// then transfer the received descriptor into its authoritative endpoint.
#[cfg(unix)]
pub(crate) fn from_owned_descriptor(
    c: &mut Context<'_>,
    fd: std::os::fd::OwnedFd,
) -> Result<RootId, RootedError> {
    binding(c)?;
    let constructor = crate::host::shared_vm::commonjs::cached_native_binding(
        c,
        "\0native:UDPConstructor",
        |_| {
            Err(RootedError::host(
                "native UDP constructor authority missing",
            ))
        },
    )?;
    let handle = c.construct_rooted(constructor, constructor, &[])?;
    let id = id(c, handle)?;
    let shared = node_state(c);
    let result = shared
        .borrow_mut()
        .modules
        .udp
        .endpoints
        .get_mut(&id)
        .ok_or_else(|| std::io::Error::from_raw_os_error(libc::EBADF))
        .and_then(|socket| socket.io.adopt_owned_descriptor(fd));
    if let Err(error) = result {
        close(c, handle, &[])?;
        return Err(RootedError::host(format!(
            "IPC UDP descriptor adoption failed: {error}"
        )));
    }
    Ok(handle)
}
