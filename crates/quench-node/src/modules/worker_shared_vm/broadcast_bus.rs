//! The process-wide broadcast channel registry: the open endpoints subscribed under each
//! channel name, and delivery of a message to every other endpoint of that name.

use super::*;
use quench_stack::lazy::{Fresh, Lazy};
use std::collections::HashMap;
use std::sync::{Mutex, Weak};

/// Every broadcast channel endpoint in the process, by channel name.
static BROADCAST_CHANNELS: Mutex<Lazy<Fresh<HashMap<String, Vec<Weak<Endpoint>>>>>> =
    Mutex::new(Lazy::new(()));

fn broadcast_channels<T>(update: impl FnOnce(&mut HashMap<String, Vec<Weak<Endpoint>>>) -> T) -> T {
    let mut channels = BROADCAST_CHANNELS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Ok(channels) = channels.demand_mut(());
    update(channels)
}

/// Subscribe the broadcast channel `object` to `name`; returns its port id.
pub(super) fn subscribe(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
) -> Result<u64, RootedError> {
    let endpoint = Endpoint::lone();
    broadcast_channels(|channels| {
        channels
            .entry(name.to_owned())
            .or_default()
            .push(Arc::downgrade(&endpoint))
    });
    let id = register(c, endpoint, Some(name.to_owned()))?;
    let retained = c.retain(object)?;
    with_port(c, id, |port| port.object = retained);
    Ok(id)
}

/// Close a broadcast channel's endpoint: it receives nothing more and leaves this VM.
pub(super) fn unsubscribe(c: &mut Context<'_>, id: u64) {
    let removed = state(c).borrow_mut().modules.messaging.ports.remove(id);
    if let Some(port) = removed {
        port.endpoint.close();
        c.release_root(port.object);
        if let Some(name) = port.broadcast {
            broadcast_channels(|channels| {
                if let Some(subscribers) = channels.get_mut(&name) {
                    subscribers.retain(|subscriber| {
                        subscriber
                            .upgrade()
                            .is_some_and(|endpoint| !endpoint.is_closed())
                    });
                }
            });
        }
    }
}

/// Deliver `value` to every other open channel subscribed under the sender's name.
pub(super) fn broadcast(c: &mut Context<'_>, id: u64, value: RootId) -> Result<(), RootedError> {
    let sender = state(c)
        .borrow()
        .modules
        .messaging
        .ports
        .get(id)
        .map(|port| (port.endpoint.clone(), port.broadcast.clone()));
    let Some((sender, Some(name))) = sender else {
        return Ok(());
    };
    let receivers: Vec<Arc<Endpoint>> = broadcast_channels(|channels| {
        channels
            .get(&name)
            .into_iter()
            .flatten()
            .filter_map(Weak::upgrade)
            .filter(|endpoint| !Arc::ptr_eq(endpoint, &sender) && !endpoint.is_closed())
            .collect()
    });
    for receiver in receivers {
        let message = serialize(c, value, no_transfers(), None)?;
        receiver.deliver(message);
    }
    Ok(())
}
