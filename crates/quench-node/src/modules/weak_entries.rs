//! Tables of entries that hold a host weak root: the one prune (entries the collector reclaimed)
//! and drain (every entry at teardown). An entry names its weak root through `HasIdentity`; the
//! owning table adds what else the entry releases through the `on_dead` hook.

use crate::host::NodeHost;
use quench_runtime::{CollectionContext, HostWeakRoot, NativeContext, Runtime};
use std::collections::HashMap;
use std::hash::Hash;

/// An entry that holds a host weak root.
pub(crate) trait HasIdentity {
    fn identity(&self) -> HostWeakRoot;
}

/// A host that answers for the weak roots its tables hold.
pub(crate) trait WeakRoots {
    fn weak_is_live(&self, identity: HostWeakRoot) -> bool;
    fn weak_release(&mut self, identity: HostWeakRoot);
}

/// The host's own methods answer for its weak roots: the runtime, a native callback's context
/// and a collection hook's context.
macro_rules! weak_roots_of {
    ($($host:ty),+) => {$(
        impl WeakRoots for $host {
            fn weak_is_live(&self, identity: HostWeakRoot) -> bool {
                self.host_weak_root_is_live(identity)
            }

            fn weak_release(&mut self, identity: HostWeakRoot) {
                self.release_host_weak_root(identity);
            }
        }
    )+};
}
weak_roots_of!(Runtime<NodeHost>, NativeContext<'_>, CollectionContext<'_>);

/// Implements `HasIdentity` for types whose `identity` field is the weak root.
macro_rules! identified_by_field {
    ($($ty:ty),+ $(,)?) => {
        $(impl $crate::modules::weak_entries::HasIdentity for $ty {
            fn identity(&self) -> quench_runtime::HostWeakRoot {
                self.identity
            }
        })+
    };
}
pub(crate) use identified_by_field;

impl HasIdentity for (HostWeakRoot, u64) {
    fn identity(&self) -> HostWeakRoot {
        self.0
    }
}

/// Removes the entries whose weak root is dead, in table order, without releasing them yet.
pub(crate) fn take_dead<T: HasIdentity>(entries: &mut Vec<T>, host: &impl WeakRoots) -> Vec<T> {
    let (dead, live) = std::mem::take(entries)
        .into_iter()
        .partition(|entry| !host.weak_is_live(entry.identity()));
    *entries = live;
    dead
}

/// Runs `on_dead` on each dead entry, then releases its weak root.
pub(crate) fn retire<T: HasIdentity, H: WeakRoots>(
    dead: Vec<T>,
    host: &mut H,
    mut on_dead: impl FnMut(&mut H, T),
) {
    for entry in dead {
        let identity = entry.identity();
        on_dead(host, entry);
        host.weak_release(identity);
    }
}

/// Drops the entries whose weak root is dead, releasing each one, with `on_dead` run first.
pub(crate) fn prune_with<T: HasIdentity, H: WeakRoots>(
    entries: &mut Vec<T>,
    host: &mut H,
    on_dead: impl FnMut(&mut H, T),
) {
    let dead = take_dead(entries, &*host);
    retire(dead, host, on_dead);
}

/// Drops the entries whose weak root is dead, releasing each one.
pub(crate) fn prune<T: HasIdentity, H: WeakRoots>(entries: &mut Vec<T>, host: &mut H) {
    prune_with(entries, host, |_, _| {});
}

/// Drops the handle-table entries whose weak root is dead, releasing each one.
pub(crate) fn prune_handles<T: HasIdentity, H: WeakRoots>(
    table: &mut crate::handle_table::HandleTable<T>,
    host: &mut H,
) {
    let dead = table
        .iter()
        .filter(|(_, entry)| !host.weak_is_live(entry.identity()))
        .map(|(handle, _)| handle)
        .collect::<Vec<_>>();
    for handle in dead {
        if let Some(entry) = table.remove(handle) {
            host.weak_release(entry.identity());
        }
    }
}

/// Drops the map entries whose weak root is dead, releasing each one.
pub(crate) fn prune_map<K: Copy + Eq + Hash, T: HasIdentity, H: WeakRoots>(
    map: &mut HashMap<K, T>,
    host: &mut H,
) {
    let dead = map
        .iter()
        .filter(|(_, entry)| !host.weak_is_live(entry.identity()))
        .map(|(key, _)| *key)
        .collect::<Vec<_>>();
    for key in dead {
        if let Some(entry) = map.remove(&key) {
            host.weak_release(entry.identity());
        }
    }
}

/// Empties the table, releasing every entry's weak root, with `on_each` run first.
pub(crate) fn drain_with<T: HasIdentity, H: WeakRoots>(
    entries: &mut Vec<T>,
    host: &mut H,
    on_each: impl FnMut(&mut H, T),
) {
    let all = std::mem::take(entries);
    retire(all, host, on_each);
}

/// Empties the table, releasing every entry's weak root.
pub(crate) fn drain<T: HasIdentity, H: WeakRoots>(entries: &mut Vec<T>, host: &mut H) {
    drain_with(entries, host, |_, _| {});
}
