//! Named channels: the registry of subscribers, the activity state of a channel, subscribe and publish.

use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attrs, Attr, Key};
use super::*;

fn channels_get(c: &mut Context<'_>, name: RootId) -> Outcome {
    let channels = api_member(c, api::CHANNELS)?;
    let map_get = api_member(c, api::MAP_GET)?;
    c.call_rooted(map_get, channels, &[name])
}

/// `new Channel(name)`: an inactive channel, which `channel(name)` finds from now on.
pub(crate) fn channel_constructor(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    crate::modules::util_shared_vm::require_new(c, "Channel", None)?;
    let name = arg(c, args, 0);
    let undefined = c.undefined();
    put(c, receiver, SUBSCRIBERS, undefined)?;
    put(c, receiver, STORES, undefined)?;
    put(c, receiver, NAME, name)?;
    let key = if c.value_type_rooted(name) == Some(ValueType::String) {
        name
    } else {
        let shared = node_state(c);
        let ordinal = {
            let mut state = shared.borrow_mut();
            let ordinal = state.modules.diagnostics.next_ordinal;
            state.modules.diagnostics.next_ordinal += 1;
            ordinal
        };
        c.number(ordinal as f64)
    };
    let slot = api_member(c, api::SLOT)?;
    define_data(c, receiver, &[(Key::Rooted(slot), key)], Attrs::of(&[]))?;
    let channels = api_member(c, api::CHANNELS)?;
    let map_set = api_member(c, api::MAP_SET)?;
    c.call_rooted(map_set, channels, &[name, receiver])?;
    Ok(undefined)
}

/// The registry key a channel carries, text holding a string name; none for another value.
fn channel_key(
    c: &mut Context<'_>,
    channel: RootId,
) -> Result<Option<(Option<String>, u64)>, RootedError> {
    if !c.is_object_rooted(channel)? {
        return Ok(None);
    }
    let slot = api_member(c, api::SLOT)?;
    let key = c.get_property_rooted(channel, slot)?;
    if let Some(name) = c.string_text(key)? {
        return Ok(Some((Some(name), 0)));
    }
    Ok(c.rooted_value(key)
        .and_then(|value| value.as_number())
        .map(|ordinal| (None, ordinal as u64)))
}

fn borrow_key(key: &(Option<String>, u64)) -> ChannelKey<'_> {
    match key {
        (Some(name), _) => ChannelKey::Name(name),
        (None, ordinal) => ChannelKey::Ordinal(*ordinal),
    }
}

/// `Channel[Symbol.hasInstance]`: a channel in either state.
pub(crate) fn channel_has_instance(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 0);
    let is_channel = is_channel(c, value)?;
    Ok(c.boolean(is_channel))
}

/// `ObjectGetPrototypeOf(value)` is `Channel.prototype` or `ActiveChannel.prototype`.
pub(super) fn is_channel(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    if is_nullish(c, value) {
        let error = c.type_error_rooted("Cannot convert undefined or null to object")?;
        return Err(c.throw(error));
    }
    if !c.is_object_rooted(value)? {
        return Ok(false);
    }
    let prototype = c.prototype_rooted(value)?;
    for member in [api::CHANNEL_PROTOTYPE, api::ACTIVE_PROTOTYPE] {
        let candidate = api_member(c, member)?;
        if c.strict_equal_rooted(prototype, candidate)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn is_active(c: &mut Context<'_>, channel: RootId) -> Result<bool, RootedError> {
    let prototype = c.prototype_rooted(channel)?;
    let active = api_member(c, api::ACTIVE_PROTOTYPE)?;
    c.strict_equal_rooted(prototype, active)
}

/// `markActive`: an inactive channel becomes active with no subscriber or store.
fn activate(c: &mut Context<'_>, channel: RootId) -> Result<(), RootedError> {
    if is_active(c, channel)? {
        return Ok(());
    }
    let active = api_member(c, api::ACTIVE_PROTOTYPE)?;
    c.set_prototype_rooted(channel, active)?;
    let subscribers = c.array_rooted(&[])?;
    put(c, channel, SUBSCRIBERS, subscribers)?;
    let map = api_member(c, api::MAP)?;
    let stores = c.construct_rooted(map, map, &[])?;
    let store_map = api_member(c, api::STORE_MAP_PROTOTYPE)?;
    c.set_prototype_rooted(stores, store_map)?;
    put(c, channel, STORES, stores)
}

/// The bound stores of `channel`, `[store, transform, ...]` in binding order.
pub(super) fn store_entries(
    c: &mut Context<'_>,
    channel: RootId,
) -> Result<Vec<RootId>, RootedError> {
    let stores = get(c, channel, STORES)?;
    if !c.is_object_rooted(stores)? {
        return Ok(Vec::new());
    }
    Ok(c.collection_preview_rooted(stores)?
        .map(|preview| preview.entries)
        .unwrap_or_default())
}

/// `maybeMarkInactive`: a channel with no subscriber and no store becomes inactive.
fn deactivate_if_idle(
    c: &mut Context<'_>,
    channel: RootId,
    key: ChannelKey<'_>,
) -> Result<(), RootedError> {
    let subscribed = !node_state(c)
        .borrow()
        .modules
        .diagnostics
        .subscribers(key)
        .is_empty();
    if subscribed || !store_entries(c, channel)?.is_empty() {
        return Ok(());
    }
    let inactive = api_member(c, api::CHANNEL_PROTOTYPE)?;
    c.set_prototype_rooted(channel, inactive)?;
    let undefined = c.undefined();
    put(c, channel, SUBSCRIBERS, undefined)?;
    put(c, channel, STORES, undefined)
}

/// `_subscribers` after a change: a new array of the registry list, as Node copies on write.
fn project_subscribers(
    c: &mut Context<'_>,
    channel: RootId,
    key: ChannelKey<'_>,
) -> Result<(), RootedError> {
    let subscribers = node_state(c)
        .borrow()
        .modules
        .diagnostics
        .subscribers(key)
        .to_vec();
    let subscribers = c.array_rooted(&subscribers)?;
    put(c, channel, SUBSCRIBERS, subscribers)
}

/// `subscribe(subscription)`: `subscription` joins the channel's subscribers, again if it is
/// one already.
pub(crate) fn channel_subscribe(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    let subscription = arg(c, args, 0);
    let Some(key) = channel_key(c, receiver)? else {
        return Ok(c.undefined());
    };
    activate(c, receiver)?;
    if !c.is_callable_rooted(subscription)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c,
            subscription,
            "subscription",
            "function",
        )?);
    }
    let retained = c.retain(subscription)?;
    let key = borrow_key(&key);
    node_state(c)
        .borrow_mut()
        .modules
        .diagnostics
        .subscribers_mut(key)
        .push(retained);
    project_subscribers(c, receiver, key)?;
    Ok(c.undefined())
}

/// `unsubscribe(subscription)`: whether the first subscription of `subscription` was removed.
pub(crate) fn channel_unsubscribe(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    let subscription = arg(c, args, 0);
    let Some(key) = channel_key(c, receiver)? else {
        return Ok(c.boolean(false));
    };
    let key = borrow_key(&key);
    let subscribers = node_state(c)
        .borrow()
        .modules
        .diagnostics
        .subscribers(key)
        .to_vec();
    let mut found = None;
    for (index, subscriber) in subscribers.into_iter().enumerate() {
        if c.strict_equal_rooted(subscriber, subscription)? {
            found = Some(index);
            break;
        }
    }
    let Some(index) = found else {
        return Ok(c.boolean(false));
    };
    let removed = {
        let shared = node_state(c);
        let mut state = shared.borrow_mut();
        let removed = state.modules.diagnostics.subscribers_mut(key).remove(index);
        state.modules.diagnostics.remove_if_empty(key);
        removed
    };
    c.release_root(removed);
    project_subscribers(c, receiver, key)?;
    deactivate_if_idle(c, receiver, key)?;
    Ok(c.boolean(true))
}

/// `bindStore(store, transform)`: `runStores` enters `store` with `transform(data)`; binding a
/// bound store replaces its transform.
pub(crate) fn channel_bind_store(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    if channel_key(c, receiver)?.is_none() {
        return Ok(c.undefined());
    }
    activate(c, receiver)?;
    let store = arg(c, args, 0);
    let transform = arg(c, args, 1);
    let stores = get(c, receiver, STORES)?;
    let map_set = api_member(c, api::MAP_SET)?;
    c.call_rooted(map_set, stores, &[store, transform])?;
    Ok(c.undefined())
}

/// `unbindStore(store)`: whether `store` was bound.
pub(crate) fn channel_unbind_store(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    let Some(key) = channel_key(c, receiver)? else {
        return Ok(c.boolean(false));
    };
    let stores = get(c, receiver, STORES)?;
    if !c.is_object_rooted(stores)? {
        return Ok(c.boolean(false));
    }
    let store = arg(c, args, 0);
    let map_delete = api_member(c, api::MAP_DELETE)?;
    let removed = c.call_rooted(map_delete, stores, &[store])?;
    if !c.truthy_rooted(removed)? {
        return Ok(c.boolean(false));
    }
    deactivate_if_idle(c, receiver, borrow_key(&key))?;
    Ok(c.boolean(true))
}

/// `get hasSubscribers`: whether the prototype is `ActiveChannel`'s (the getter's data).
pub(crate) fn channel_has_subscribers_getter(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Outcome {
    c.host_function_data()
}

/// Calls each subscriber of `key` with `message` and `name`, as the list stood when the
/// publish began; a subscriber's throw reaches the uncaught-exception path on the next tick
/// and the rest still run.
fn deliver(
    c: &mut Context<'_>,
    key: ChannelKey<'_>,
    message: RootId,
    name: RootId,
) -> Result<(), RootedError> {
    let retained = node_state(c)
        .borrow()
        .modules
        .diagnostics
        .subscribers(key)
        .to_vec();
    let subscribers = retained
        .into_iter()
        .filter_map(|root| c.scope_root(root))
        .collect::<Vec<_>>();
    let undefined = c.undefined();
    for subscriber in subscribers {
        match c.call_rooted(subscriber, undefined, &[message, name]) {
            Ok(_) => {}
            Err(RootedError {
                exception: Some(exception),
                ..
            }) => queue_uncaught(c, exception)?,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// `publish(message)`: every subscriber receives `message` and the channel's name.
pub(crate) fn channel_publish(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    let message = arg(c, args, 0);
    if let Some(key) = channel_key(c, receiver)? {
        let name = get(c, receiver, NAME)?;
        deliver(c, borrow_key(&key), message, name)?;
    }
    Ok(c.undefined())
}

/// `channel(name)`: the channel named `name`, made on first use.
pub(crate) fn channel(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let name = arg(c, args, 0);
    channel_named(c, name)
}

pub(super) fn channel_named(c: &mut Context<'_>, name: RootId) -> Outcome {
    let existing = channels_get(c, name)?;
    if c.truthy_rooted(existing)? {
        return Ok(existing);
    }
    if !matches!(
        c.value_type_rooted(name),
        Some(ValueType::String | ValueType::Symbol)
    ) {
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                name,
                "channel",
                "one of type string or symbol",
            )?,
        );
    }
    let class = api_member(c, api::CHANNEL_CLASS)?;
    c.construct_rooted(class, class, &[name])
}

/// `subscribe(name, subscription)`: `channel(name).subscribe(subscription)`.
pub(crate) fn subscribe(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let name = arg(c, args, 0);
    let subscription = arg(c, args, 1);
    let channel = channel_named(c, name)?;
    call_method(c, channel, "subscribe", &[subscription])
}

/// `unsubscribe(name, subscription)`: `channel(name).unsubscribe(subscription)`.
pub(crate) fn unsubscribe(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let name = arg(c, args, 0);
    let subscription = arg(c, args, 1);
    let channel = channel_named(c, name)?;
    call_method(c, channel, "unsubscribe", &[subscription])
}

/// `hasSubscribers(name)`: the `hasSubscribers` of the channel named `name`, false with none.
pub(crate) fn has_subscribers(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let name = arg(c, args, 0);
    let channel = channels_get(c, name)?;
    if !c.truthy_rooted(channel)? {
        return Ok(c.boolean(false));
    }
    get(c, channel, "hasSubscribers")
}

/// Whether channel `name` has a subscriber, which a publish delivers its message to.
pub(crate) fn channel_has_subscribers(state: &crate::host::SharedNodeState, name: &str) -> bool {
    !state
        .modules
        .diagnostics
        .subscribers(ChannelKey::Name(name))
        .is_empty()
}

/// A host publish on channel `name`, as the channel's `publish` delivers it: HTTP, net and
/// the module loader own their timing and payload shape.
pub(crate) fn publish_named(
    c: &mut Context<'_>,
    name: &str,
    message: RootId,
) -> Result<(), RootedError> {
    if !channel_has_subscribers(&node_state(c).borrow(), name) {
        return Ok(());
    }
    let name_value = c.string_rooted(name);
    deliver(c, ChannelKey::Name(name), message, name_value)
}
