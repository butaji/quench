//! `diagnostics_channel` (`lib/diagnostics_channel.js`): named channels, their bound stores
//! and tracing channels.
//!
//! The host registry (`SharedDiagnosticsState`) owns every channel's subscribers: the
//! module's `publish` and the host's publishers (HTTP, net, child_process, module loading)
//! deliver through the same lists. A channel object carries its registry key in a private
//! slot. Its prototype is its activity state, as in Node: `subscribe` and `bindStore` switch
//! it to `ActiveChannel`, the last removal back to `Channel`; `_subscribers` projects the
//! registry list and `_stores` holds its bound stores.

#[path = "diagnostics_channel_shared_vm/channels.rs"]
mod channels;
#[path = "diagnostics_channel_shared_vm/setup.rs"]
mod setup;
#[path = "diagnostics_channel_shared_vm/stores.rs"]
mod stores;
#[path = "diagnostics_channel_shared_vm/traces.rs"]
mod traces;
#[path = "diagnostics_channel_shared_vm/tracing.rs"]
mod tracing;

use super::event_target_shared_vm::{queue_uncaught, require_new};
use crate::modules::js::{Context, Outcome, arg, call_method, get, is_nullish, is_undefined, put};
use crate::{
    host::shared_vm::{MarkedOperation, marked_operation},
    modules::js::node_state,
};
use quench_runtime::{DescriptorFields, RootId, RootedError, ValueType};
use std::collections::HashMap;

pub(crate) use channels::{
    channel, channel_bind_store, channel_constructor, channel_has_instance,
    channel_has_subscribers, channel_has_subscribers_getter, channel_publish, channel_subscribe,
    channel_unbind_store, channel_unsubscribe, has_subscribers, publish_named, subscribe,
    unsubscribe,
};
use channels::{channel_named, is_channel, store_entries};
pub(crate) use setup::{inert_constructor, module};
pub(crate) use stores::{channel_run_stores, run_stores_next};
pub(crate) use traces::{
    trace_callback, trace_callback_body, trace_callback_continue, trace_promise,
    trace_promise_body, trace_reject, trace_resolve, trace_sync, trace_sync_body,
    trace_wrapped_callback,
};
pub(crate) use tracing::{
    tracing_channel, tracing_constructor, tracing_has_subscribers, tracing_subscribe,
    tracing_unsubscribe,
};

#[derive(Default)]
pub(crate) struct SharedDiagnosticsState {
    /// The subscribers of each channel named by a string, in subscription order.
    pub(crate) channels: HashMap<String, Vec<RootId>>,
    /// The subscribers of each channel named by another value, by the ordinal it carries.
    identified: HashMap<u64, Vec<RootId>>,
    next_ordinal: u64,
    api: Option<RootId>,
    pub(crate) module: Option<RootId>,
}

/// A channel's registry key: its string name, or the ordinal a channel named otherwise
/// (a symbol) was given, since only strings key the registry by value.
#[derive(Clone, Copy)]
enum ChannelKey<'a> {
    Name(&'a str),
    Ordinal(u64),
}

impl SharedDiagnosticsState {
    fn subscribers(&self, key: ChannelKey<'_>) -> &[RootId] {
        let list = match key {
            ChannelKey::Name(name) => self.channels.get(name),
            ChannelKey::Ordinal(ordinal) => self.identified.get(&ordinal),
        };
        list.map_or(&[], Vec::as_slice)
    }

    fn subscribers_mut(&mut self, key: ChannelKey<'_>) -> &mut Vec<RootId> {
        match key {
            ChannelKey::Name(name) => self.channels.entry(name.to_owned()).or_default(),
            ChannelKey::Ordinal(ordinal) => self.identified.entry(ordinal).or_default(),
        }
    }

    fn remove_if_empty(&mut self, key: ChannelKey<'_>) {
        match key {
            ChannelKey::Name(name) => {
                if self.channels.get(name).is_some_and(Vec::is_empty) {
                    self.channels.remove(name);
                }
            }
            ChannelKey::Ordinal(ordinal) => {
                if self.identified.get(&ordinal).is_some_and(Vec::is_empty) {
                    self.identified.remove(&ordinal);
                }
            }
        }
    }
}

/// A channel's own fields, in Node's definition order.
const SUBSCRIBERS: &str = "_subscribers";

const STORES: &str = "_stores";

pub(crate) use crate::modules::keys::NAME;

/// The members of the group's shared data (`SharedDiagnosticsState::api`).
mod api {
    pub(crate) use crate::modules::keys::SLOT;
    /// The channels by name (a `Map`), as `channel(name)` finds them.
    pub(super) const CHANNELS: &str = "channels";
    pub(crate) use crate::modules::keys::MAP;
    pub(super) const MAP_GET: &str = "mapGet";
    pub(crate) use crate::modules::keys::MAP_SET;
    pub(super) const MAP_DELETE: &str = "mapDelete";
    pub(super) const STORE_MAP_PROTOTYPE: &str = "storeMapPrototype";
    pub(super) const CHANNEL_PROTOTYPE: &str = "channelPrototype";
    pub(super) const ACTIVE_PROTOTYPE: &str = "activePrototype";
    pub(super) const CHANNEL_CLASS: &str = "channelClass";
    pub(super) const TRACING_CLASS: &str = "tracingClass";
    pub(super) const PROMISE: &str = "Promise";
    pub(super) const PROMISE_RESOLVE: &str = "promiseResolve";
    pub(super) const PROMISE_REJECT: &str = "promiseReject";
    pub(super) const PROMISE_THEN: &str = "promiseThen";
}

/// A traced call: the call's own fields, then its tracing channel's event channels, which
/// are named after the events they carry (`TRACE_EVENTS`).
const TRACE_FRAME: [&str; 9] = [
    "function",
    "receiver",
    "arguments",
    "context",
    "start",
    "end",
    "asyncStart",
    "asyncEnd",
    "error",
];

const TRACE_CALL_FIELDS: usize = 4;

const TRACE_EVENTS: &[&str] = TRACE_FRAME.split_at(TRACE_CALL_FIELDS).1;

/// `thisArg` of `traceSync`, `tracePromise` and `runStores`: the third argument.
const THIS_ARGUMENT: usize = 2;
/// Where `traceSync`, `tracePromise` and `runStores` forward their own arguments.
const FORWARDED_ARGUMENTS: usize = 3;

fn shared_api(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let api = node_state(c).borrow().modules.diagnostics.api;
    match api {
        Some(api) => Ok(api),
        None => {
            module(c)?;
            api_data(c)
        }
    }
}

fn api_data(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    node_state(c)
        .borrow()
        .modules
        .diagnostics
        .api
        .ok_or_else(|| RootedError::host("diagnostics_channel data missing"))
}

fn api_member(c: &mut Context<'_>, name: &str) -> Outcome {
    let api = shared_api(c)?;
    get(c, api, name)
}

crate::host::startup_snapshot::host_snap_struct!(SharedDiagnosticsState {
    channels,
    identified,
    next_ordinal,
    api,
    module
});
