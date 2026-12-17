//! One native key owner per weak JS KeyObjectHandle identity. Slot tuples and
//! classes project this owner; queued requests retain the same immutable Arc.
#[cfg(quench_openssl_provider)]
use super::crypto_asymmetric::OwnedKey;
use super::crypto_secret_material::Material;
use crate::host::NodeHost;
use crate::modules::js::{node_state, Context};
use crate::modules::weak_entries;
use quench_runtime::{HostWeakRoot, RootId, RootedError, Runtime};
use std::sync::Arc;
#[derive(Clone)]
enum Value {
    Secret(Arc<Material>),
    #[cfg(quench_openssl_provider)]
    Asymmetric(Arc<OwnedKey>),
}
struct Handle {
    identity: HostWeakRoot,
    value: Value,
}
weak_entries::identified_by_field!(Handle);
#[derive(Default)]
pub(crate) struct State {
    handles: Vec<Handle>,
}
fn lookup(c: &mut Context<'_>, handle: RootId) -> Result<Option<Value>, RootedError> {
    let shared = node_state(c);
    for entry in &shared.borrow().modules.crypto_key_material.handles {
        if let Some(value) = c.resolve_host_weak_root(entry.identity) {
            if c.strict_equal_rooted(value, handle)? {
                return Ok(Some(entry.value.clone()));
            }
        }
    }
    Ok(None)
}
pub(crate) fn secret(
    c: &mut Context<'_>,
    handle: RootId,
) -> Result<Option<Arc<Material>>, RootedError> {
    Ok(match lookup(c, handle)? {
        Some(Value::Secret(value)) => Some(value),
        _ => None,
    })
}
#[cfg(quench_openssl_provider)]
pub(crate) fn asymmetric(
    c: &mut Context<'_>,
    handle: RootId,
) -> Result<Option<Arc<OwnedKey>>, RootedError> {
    Ok(match lookup(c, handle)? {
        Some(Value::Asymmetric(value)) => Some(value),
        _ => None,
    })
}
pub(crate) fn register_secret(
    c: &mut Context<'_>,
    handle: RootId,
    value: Arc<Material>,
) -> Result<(), RootedError> {
    register(c, handle, Value::Secret(value))
}
#[cfg(quench_openssl_provider)]
pub(crate) fn register_asymmetric(
    c: &mut Context<'_>,
    handle: RootId,
    value: Arc<OwnedKey>,
) -> Result<(), RootedError> {
    register(c, handle, Value::Asymmetric(value))
}
fn register(c: &mut Context<'_>, handle: RootId, value: Value) -> Result<(), RootedError> {
    prune_context(c);
    let shared = node_state(c);
    let mut replace = None;
    for (index, entry) in shared
        .borrow()
        .modules
        .crypto_key_material
        .handles
        .iter()
        .enumerate()
    {
        if let Some(old) = c.resolve_host_weak_root(entry.identity) {
            if c.strict_equal_rooted(old, handle)? {
                replace = Some(index);
                break;
            }
        }
    }
    if let Some(index) = replace {
        shared.borrow_mut().modules.crypto_key_material.handles[index].value = value;
        return Ok(());
    }
    let identity = c.host_weak_root(handle)?;
    shared
        .borrow_mut()
        .modules
        .crypto_key_material
        .handles
        .push(Handle { identity, value });
    Ok(())
}
pub(crate) fn prune_context(c: &mut Context<'_>) {
    let shared = node_state(c);
    weak_entries::prune(
        &mut shared.borrow_mut().modules.crypto_key_material.handles,
        c,
    );
}
impl crate::host::Teardown for State {
    fn teardown(runtime: &mut Runtime<NodeHost>) {
        let shared = runtime.host_mut().shared_state();
        weak_entries::drain(
            &mut shared.borrow_mut().modules.crypto_key_material.handles,
            runtime,
        );
    }

    fn prune(runtime: &mut Runtime<NodeHost>) {
        let shared = runtime.host_mut().shared_state();
        weak_entries::prune(
            &mut shared.borrow_mut().modules.crypto_key_material.handles,
            runtime,
        );
    }
}

crate::host::startup_snapshot::snap_empty!(State { handles } "key material");
