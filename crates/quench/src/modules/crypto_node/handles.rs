//! The handle table: each stateful guest object's native state, its release when the
//! collector reclaims the object or the VM shuts down, and the receiver checks that reach it.

use super::*;
use crate::host::SharedNodeState;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::define_data;
use std::cell::RefCell;
use std::rc::Rc;

/// The table sweeps no earlier than this many live handles.
const SWEEP_FLOOR: usize = 64;

/// The table sweeps again once it doubles its size after the last sweep.
const SWEEP_GROWTH: usize = 2;

impl State {
    fn live(&self) -> usize {
        self.handles.len() - self.vacant.len()
    }

    fn release(&mut self, index: usize) -> Option<HostWeakRoot> {
        let handle = self.handles.get_mut(index)?.take()?;
        self.vacant.push(index);
        Some(handle.owner)
    }

    fn dead(&self, is_live: impl Fn(HostWeakRoot) -> bool) -> Vec<usize> {
        let entries = self.handles.iter().enumerate();
        entries
            .filter_map(|(index, handle)| {
                handle
                    .as_ref()
                    .filter(|handle| !is_live(handle.owner))
                    .map(|_| index)
            })
            .collect()
    }

    /// A snapshot holds the module a preload built (its intrinsics), never a native handle:
    /// the handle table must be empty, and a restored process starts its own.
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        crate::host::startup_snapshot::require_quiescent(self.live() == 0, "crypto state")?;
        quench_runtime::snapshot::Snap::snap(&self.intrinsics, writer)
    }

    pub(crate) fn read_snapshot(
        &mut self,
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        self.intrinsics = quench_runtime::snapshot::Snap::unsnap(reader)?;
        Ok(())
    }
}

/// Releases the handles `dead` names, handing each one's weak root to `release`.
fn release_each(
    shared: &Rc<RefCell<SharedNodeState>>,
    dead: Vec<usize>,
    mut release: impl FnMut(HostWeakRoot),
) {
    for index in dead {
        let owner = shared.borrow_mut().modules.crypto.release(index);
        if let Some(owner) = owner {
            release(owner);
        }
    }
}

/// Stores `handle` in the lowest vacant slot, or at the end of the table.
fn insert(table: &mut State, handle: Handle) -> usize {
    match table.vacant.pop() {
        Some(index) => {
            table.handles[index] = Some(handle);
            index
        }
        None => {
            table.handles.push(Some(handle));
            table.handles.len() - 1
        }
    }
}

/// Gives `object` its native state.
pub(crate) fn attach(
    c: &mut Context<'_>,
    object: RootId,
    native: Native,
) -> Result<(), RootedError> {
    let symbol = intrinsics(c)?.handle;
    let shared = state(c);
    let due = {
        let table = &shared.borrow().modules.crypto;
        table.live() >= SWEEP_FLOOR.max(table.live_after_sweep * SWEEP_GROWTH)
    };
    if due {
        let dead = shared
            .borrow()
            .modules
            .crypto
            .dead(|owner| c.host_weak_root_is_live(owner));
        release_each(&shared, dead, |owner| {
            c.release_host_weak_root(owner);
        });
        let live = shared.borrow().modules.crypto.live();
        shared.borrow_mut().modules.crypto.live_after_sweep = live;
    }
    let owner = c.host_weak_root(object)?;
    let index = insert(
        &mut shared.borrow_mut().modules.crypto,
        Handle { owner, native },
    );
    let index = c.number(index as f64);
    define_data(c, object, &[(Key::Rooted(symbol), index)], Attrs::of(&[]))?;
    Ok(())
}

/// The handle index `object` carries, if it is one of the module's stateful objects.
fn handle_index(c: &mut Context<'_>, object: RootId) -> Result<Option<usize>, RootedError> {
    if !c.is_object_rooted(object)? {
        return Ok(None);
    }
    let symbol = intrinsics(c)?.handle;
    let Some(fields) = c.own_property_fields_rooted(object, symbol)? else {
        return Ok(None);
    };
    let index = fields
        .value
        .and_then(|value| c.rooted_value(value))
        .and_then(|value| value.as_number());
    Ok(index.map(|index| index as usize))
}

/// `f` over `this`'s native when it is the one variant `f` accepts (`Some`), else Node's
/// "Illegal invocation" TypeError: the receiver check every crypto class method makes.
pub(crate) fn with_variant<R>(
    c: &mut Context<'_>,
    this: RootId,
    f: impl FnOnce(&mut Native) -> Option<R>,
) -> Result<R, RootedError> {
    let result = with_native(c, this, f)?;
    result
        .flatten()
        .ok_or_else(|| errors::throw(c, CryptoError::PlainType("Illegal invocation")))
}

/// Runs `f` over `object`'s native state; `None` when it has none.
pub(crate) fn with_native<R>(
    c: &mut Context<'_>,
    object: RootId,
    f: impl FnOnce(&mut Native) -> R,
) -> Result<Option<R>, RootedError> {
    let Some(index) = handle_index(c, object)? else {
        return Ok(None);
    };
    let shared = state(c);
    let mut table = shared.borrow_mut();
    Ok(table
        .modules
        .crypto
        .handles
        .get_mut(index)
        .and_then(Option::as_mut)
        .map(|handle| f(&mut handle.native)))
}

/// Releases every handle at shutdown.
impl crate::host::Teardown for State {
    fn teardown(runtime: &mut Runtime<NodeHost>) {
        let shared = runtime.host_mut().shared_state();
        let handles = std::mem::take(&mut shared.borrow_mut().modules.crypto.handles);
        shared.borrow_mut().modules.crypto.vacant.clear();
        for handle in handles.into_iter().flatten() {
            runtime.release_host_weak_root(handle.owner);
        }
    }

    /// Releases the state of objects the collector reclaimed (the idle hook).
    fn prune(runtime: &mut Runtime<NodeHost>) {
        let shared = runtime.host_mut().shared_state();
        let dead = shared
            .borrow()
            .modules
            .crypto
            .dead(|owner| runtime.host_weak_root_is_live(owner));
        release_each(&shared, dead, |owner| {
            runtime.release_host_weak_root(owner);
        });
    }
}
