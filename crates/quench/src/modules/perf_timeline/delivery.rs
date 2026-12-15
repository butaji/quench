//! Delivery: an entry is buffered by each connected observer of its type, and the observers
//! with entries to deliver are called back on a later immediate with an entry list.
use super::buffers::{record_text, sorted};
use super::observers::{connected_index, take_records};
use super::*;
use crate::host::shared_vm::operation;

/// `enqueue(entry)`: `entry` buffered by each connected observer of its type, delivered on a
/// later immediate.
pub(crate) fn enqueue(c: &mut Context<'_>, entry: RootId) -> Result<(), RootedError> {
    let Some(kind) = record_text(c, entry, "entryType")? else {
        return Err(type_error_arg(c, entry, "entry", "PerformanceEntry"));
    };
    let observing = timeline(c, |timeline| {
        (0..timeline.observers.len())
            .filter(|&index| timeline.observers[index].types.contains(&kind))
            .collect::<Vec<_>>()
    });
    for index in observing {
        deliver_at(c, index, entry)?;
    }
    Ok(())
}

/// `kMaybeBuffer`: the entry buffered by connected observer `index`, which becomes pending.
fn deliver_at(c: &mut Context<'_>, index: usize, entry: RootId) -> Result<(), RootedError> {
    let retained = c.retain(entry)?;
    let schedule = timeline(c, |timeline| {
        let observer = &mut timeline.observers[index];
        observer.buffer.push(retained);
        let object = observer.object;
        if !timeline.pending.contains(&object) {
            timeline.pending.push(object);
        }
        !std::mem::replace(&mut timeline.dispatch_queued, true)
    });
    if schedule {
        let dispatch = c.host_function(operation!("perfObserversDispatch"))?;
        let undefined = c.undefined();
        crate::modules::timers_shared_vm::set_immediate(c, undefined, &[dispatch])?;
    }
    Ok(())
}

/// A host observation (`observerCallback`): a Node entry delivered to its type's observers.
pub(crate) fn observe_node_entry(
    c: &mut Context<'_>,
    name: RootId,
    entry_type: &str,
    start: f64,
    duration: f64,
    detail: RootId,
) -> Result<(), RootedError> {
    let entry = node_entry(c, name, entry_type, start, duration, detail)?;
    enqueue(c, entry)
}

/// The pending observers' deliveries: each callback receives an entry list of what its
/// observer buffered, and the observer.
pub(crate) fn dispatch_observers(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let pending = timeline(c, |timeline| {
        timeline.dispatch_queued = false;
        std::mem::take(&mut timeline.pending)
    });
    let observers = pending
        .into_iter()
        .filter_map(|root| c.scope_root(root))
        .collect::<Vec<_>>();
    for observer in observers {
        let records = take_records(c, observer)?;
        let list = entry_list(c, records)?;
        let state = receiver_slot(c, observer, api::OBSERVER_SLOT, "PerformanceObserver")?;
        let callback = get(c, state, "callback")?;
        let undefined = c.undefined();
        c.call_rooted(callback, undefined, &[list, observer])?;
    }
    Ok(c.undefined())
}

fn entry_list(c: &mut Context<'_>, records: RootId) -> Outcome {
    let entries = c.array_like_values_rooted(records)?;
    let entries = sorted(c, entries)?;
    let list = c.object_rooted()?;
    let prototype = api_member(c, api::LIST_PROTOTYPE)?;
    c.set_prototype_rooted(list, prototype)?;
    attach_slot(c, list, api::LIST_SLOT, entries)?;
    Ok(list)
}

/// One entry buffered by one observer, as `enqueue` buffers it.
pub(super) fn deliver_to(
    c: &mut Context<'_>,
    object: RootId,
    entry: RootId,
) -> Result<(), RootedError> {
    match connected_index(c, object) {
        Some(index) => deliver_at(c, index, entry),
        None => Ok(()),
    }
}
