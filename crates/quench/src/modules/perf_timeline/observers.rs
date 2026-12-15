//! Observers: `PerformanceObserver` and the entry types it observes. `observe` connects or
//! reconfigures it, `disconnect` and `takeRecords` drain what it buffered.
use super::delivery::deliver_to;
use super::*;

/// `new PerformanceObserver(callback)`.
pub(crate) fn observer_constructor(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    crate::modules::util_shared_vm::require_new(c, "PerformanceObserver", None)?;
    let callback = arg(c, args, 0);
    validate_function(c, callback, "callback")?;
    let undefined = c.undefined();
    let state = c.record_rooted(false, &OBSERVER_FIELDS, &[callback, undefined])?;
    attach_slot(c, receiver, api::OBSERVER_SLOT, state)?;
    Ok(undefined)
}

pub(crate) fn observer_supported_types(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    api_member(c, api::SUPPORTED_ENTRY_TYPES)
}

fn connected_types(c: &mut Context<'_>, object: RootId) -> Option<Vec<String>> {
    let index = connected_index(c, object)?;
    Some(timeline(c, |timeline| {
        timeline.observers[index].types.clone()
    }))
}

/// The index of `object` among the connected observers.
pub(super) fn connected_index(c: &mut Context<'_>, object: RootId) -> Option<usize> {
    let roots = timeline(c, |timeline| {
        timeline
            .observers
            .iter()
            .map(|observer| observer.object)
            .collect::<Vec<_>>()
    });
    roots.into_iter().position(|root| {
        c.scope_root(root)
            .is_some_and(|scoped| c.strict_equal_rooted(scoped, object).unwrap_or(false))
    })
}

/// The binding's observer counts follow each observed type the host reports itself.
fn count_types(c: &mut Context<'_>, types: &[String], delta: f64) -> Result<(), RootedError> {
    for kind in types {
        crate::modules::performance_binding_shared_vm::adjust_observer_count(c, kind, delta)?;
    }
    Ok(())
}

/// `observe(options)`: the observer connected to `options.entryTypes`, or to
/// `options.type` (with what is buffered, when `options.buffered`).
pub(crate) fn observer_observe(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    let state = receiver_slot(c, receiver, api::OBSERVER_SLOT, "PerformanceObserver")?;
    let options = arg(c, args, 0);
    let options = if is_undefined(c, options) {
        c.object_rooted()?
    } else {
        options
    };
    validate_object(c, options, "options")?;
    let entry_types = get(c, options, "entryTypes")?;
    let single_type = get(c, options, "type")?;
    let buffered = get(c, options, "buffered")?;
    validate_entry_selection(c, entry_types, single_type)?;
    let kind = observation_kind(c, state, entry_types, single_type)?;
    let mut types = connected_types(c, receiver).unwrap_or_default();
    if kind == OBSERVE_MULTIPLE {
        observe_multiple(c, &mut types, entry_types)?;
    } else if !observe_single(c, receiver, &mut types, single_type, buffered)? {
        return Ok(c.undefined());
    }
    if types.is_empty() {
        disconnect(c, receiver)?;
    } else {
        connect(c, receiver, types)?;
    }
    Ok(c.undefined())
}

/// `options.entryTypes` and `options.type`: at least one, and not both.
fn validate_entry_selection(
    c: &mut Context<'_>,
    entry_types: RootId,
    single_type: RootId,
) -> Result<(), RootedError> {
    if is_undefined(c, entry_types) && is_undefined(c, single_type) {
        return Err(missing_args(c, &["options.entryTypes", "options.type"]));
    }
    if !is_nullish(c, entry_types) && !is_nullish(c, single_type) {
        return Err(
            match crate::modules::util_shared_vm::argument_value_error(
                c,
                entry_types,
                "options.entryTypes",
                "options.entryTypes can not set with options.type together",
            ) {
                Ok(error) | Err(error) => error,
            },
        );
    }
    Ok(())
}

/// The observation kind of `observer`'s state: set on the first `observe`, which may not then
/// change between a single type and multiple types.
fn observation_kind(
    c: &mut Context<'_>,
    state: RootId,
    entry_types: RootId,
    single_type: RootId,
) -> Result<f64, RootedError> {
    let kind = get(c, state, "kind")?;
    match number_option(c, kind) {
        None => {
            let kind = if !is_undefined(c, single_type) {
                OBSERVE_SINGLE
            } else {
                OBSERVE_MULTIPLE
            };
            let kind_root = c.number(kind);
            put(c, state, "kind", kind_root)?;
            Ok(kind)
        }
        Some(OBSERVE_SINGLE) if !is_undefined(c, entry_types) => Err(modification_error(
            c,
            "PerformanceObserver can not change to multiple observations",
        )),
        Some(OBSERVE_MULTIPLE) if !is_undefined(c, single_type) => Err(modification_error(
            c,
            "PerformanceObserver can not change to single observation",
        )),
        Some(kind) => Ok(kind),
    }
}

/// `options.entryTypes`: the supported types it names, each observed once. The observer's
/// previous types are released first.
fn observe_multiple(
    c: &mut Context<'_>,
    types: &mut Vec<String>,
    entry_types: RootId,
) -> Result<(), RootedError> {
    if !c.is_array_rooted(entry_types)? {
        return Err(
            match crate::modules::util_shared_vm::argument_type_error_with_expected(
                c,
                entry_types,
                "options.entryTypes",
                "string[]",
            ) {
                Ok(error) | Err(error) => error,
            },
        );
    }
    count_types(c, types.as_slice(), -1.0)?;
    types.clear();
    for value in c.array_like_values_rooted(entry_types)? {
        let Some(kind) = c.string_text(value)? else {
            continue;
        };
        if SUPPORTED_ENTRY_TYPES.contains(&kind.as_str()) && !types.contains(&kind) {
            count_types(c, std::slice::from_ref(&kind), 1.0)?;
            types.push(kind);
        }
    }
    Ok(())
}

/// `options.type`: the one supported type, with its buffered entries when `buffered`. False
/// when the type is not supported, which leaves the observer as it was.
fn observe_single(
    c: &mut Context<'_>,
    receiver: RootId,
    types: &mut Vec<String>,
    single_type: RootId,
    buffered: RootId,
) -> Result<bool, RootedError> {
    let Some(kind) = c
        .string_text(single_type)?
        .filter(|kind| SUPPORTED_ENTRY_TYPES.contains(&kind.as_str()))
    else {
        return Ok(false);
    };
    if !types.contains(&kind) {
        types.push(kind.clone());
    }
    count_types(c, std::slice::from_ref(&kind), 1.0)?;
    if c.truthy_rooted(buffered)? {
        connect(c, receiver, types.clone())?;
        let entries = buffered_entries(c, None, Some(&kind))?;
        for entry in c.array_like_values_rooted(entries)? {
            deliver_to(c, receiver, entry)?;
        }
    }
    Ok(true)
}

fn modification_error(c: &mut Context<'_>, message: &str) -> RootedError {
    let message = c.string_rooted(message);
    let kind = c.string_rooted("InvalidModificationError");
    match crate::modules::dom_exception_shared_vm::create(c, message, kind) {
        Ok(error) => c.throw(error),
        Err(error) => error,
    }
}

/// The observer connected, observing `types`.
fn connect(c: &mut Context<'_>, object: RootId, types: Vec<String>) -> Result<(), RootedError> {
    match connected_index(c, object) {
        Some(index) => timeline(c, |timeline| timeline.observers[index].types = types),
        None => {
            let object = c.retain(object)?;
            timeline(c, |timeline| {
                timeline.observers.push(Observer {
                    object,
                    types,
                    buffer: Vec::new(),
                })
            });
        }
    }
    Ok(())
}

/// `disconnect()`: the observer stops observing and forgets what it buffered.
fn disconnect(c: &mut Context<'_>, object: RootId) -> Result<(), RootedError> {
    if let Some(index) = connected_index(c, object) {
        let observer = timeline(c, |timeline| timeline.observers.remove(index));
        count_types(c, &observer.types, -1.0)?;
        timeline(c, |timeline| {
            timeline.pending.retain(|&root| root != observer.object)
        });
        for root in observer.buffer.into_iter().chain([observer.object]) {
            c.release_root(root);
        }
    }
    let state = receiver_slot(c, object, api::OBSERVER_SLOT, "PerformanceObserver")?;
    let undefined = c.undefined();
    put(c, state, "kind", undefined)
}

pub(crate) fn observer_disconnect(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    receiver_slot(c, receiver, api::OBSERVER_SLOT, "PerformanceObserver")?;
    disconnect(c, receiver)?;
    Ok(c.undefined())
}

/// The entries the observer buffered, which it no longer holds.
pub(super) fn take_records(c: &mut Context<'_>, object: RootId) -> Outcome {
    let Some(index) = connected_index(c, object) else {
        return c.array_rooted(&[]);
    };
    let retained = timeline(c, |timeline| {
        std::mem::take(&mut timeline.observers[index].buffer)
    });
    let entries = retained
        .into_iter()
        .filter_map(|root| {
            let scoped = c.scope_root(root);
            c.release_root(root);
            scoped
        })
        .collect::<Vec<_>>();
    c.array_rooted(&entries)
}

pub(crate) fn observer_take_records(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Outcome {
    take_records(c, receiver)
}

pub(crate) fn observer_inspect(c: &mut Context<'_>, receiver: RootId, args: &[RootId]) -> Outcome {
    inspect_as(c, receiver, args, "PerformanceObserver", |c| {
        let index = connected_index(c, receiver);
        let connected = c.boolean(index.is_some());
        let (types, buffer, pending) = match index {
            Some(index) => timeline(c, |timeline| {
                let observer = &timeline.observers[index];
                (
                    observer.types.clone(),
                    observer.buffer.clone(),
                    timeline.pending.contains(&observer.object),
                )
            }),
            None => (Vec::new(), Vec::new(), false),
        };
        let pending = c.boolean(pending);
        let types = types
            .iter()
            .map(|kind| c.string_rooted(kind))
            .collect::<Vec<_>>();
        let types = c.array_rooted(&types)?;
        let buffer = buffer
            .into_iter()
            .filter_map(|root| c.scope_root(root))
            .collect::<Vec<_>>();
        let buffer = c.array_rooted(&buffer)?;
        plain_object(
            c,
            &[
                ("connected", connected),
                ("pending", pending),
                ("entryTypes", types),
                ("buffer", buffer),
            ],
        )
    })
}
