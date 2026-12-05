//! Bound stores: `runStores` enters each store in turn, the last bound outermost.

use super::*;

/// A `runStores` call: the channel, its message and the call it wraps, and the stores bound
/// when it began (`[store, transform, ...]`).
const STORE_RUN: [&str; 6] = [
    "channel",
    "data",
    "function",
    "receiver",
    "arguments",
    "stores",
];

/// A store run's continuation: the run and the stores still to enter.
const STORE_STEP: [&str; 2] = ["run", "remaining"];

/// A bound store's entry in a `Map` preview: the store, then its transform.
const STORE_ENTRY_WIDTH: usize = 2;

/// `runStores(data, fn, thisArg, ...args)`: `fn` runs inside every store bound now, each
/// entered with its transform of `data` (the last bound outermost, as Node nests them),
/// after `data` is published.
pub(crate) fn channel_run_stores(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Outcome {
    let data = arg(c, args, 0);
    let function = arg(c, args, 1);
    let this = arg(c, args, THIS_ARGUMENT);
    let rest = c.array_rooted(args.get(FORWARDED_ARGUMENTS..).unwrap_or_default())?;
    let stores = store_entries(c, receiver)?;
    let remaining = stores.len() / STORE_ENTRY_WIDTH;
    let stores = c.array_rooted(&stores)?;
    let run = c.record_rooted(
        false,
        &STORE_RUN,
        &[receiver, data, function, this, rest, stores],
    )?;
    run_stores_from(c, run, remaining)
}

fn element(c: &mut Context<'_>, array: RootId, index: usize) -> Outcome {
    let key = c.number(index as f64);
    c.get_property_rooted(array, key)
}

/// The store run `run` with its first `remaining` stores still to enter.
fn run_stores_from(c: &mut Context<'_>, run: RootId, remaining: usize) -> Outcome {
    let data = get(c, run, "data")?;
    let Some(entered) = remaining.checked_sub(1) else {
        let channel = get(c, run, "channel")?;
        call_method(c, channel, "publish", &[data])?;
        let function = get(c, run, "function")?;
        let this = get(c, run, "receiver")?;
        let rest = get(c, run, "arguments")?;
        let rest = c.array_like_values_rooted(rest)?;
        return c.call_rooted(function, this, &rest);
    };
    let stores = get(c, run, "stores")?;
    let store = element(c, stores, entered * STORE_ENTRY_WIDTH)?;
    let transform = element(c, stores, entered * STORE_ENTRY_WIDTH + 1)?;
    let context = if is_undefined(c, transform) {
        data
    } else {
        let undefined = c.undefined();
        match c.call_rooted(transform, undefined, &[data]) {
            Ok(context) => context,
            Err(RootedError {
                exception: Some(exception),
                ..
            }) => {
                queue_uncaught(c, exception)?;
                return run_stores_from(c, run, entered);
            }
            Err(error) => return Err(error),
        }
    };
    let remaining = c.number(entered as f64);
    let step = c.record_rooted(false, &STORE_STEP, &[run, remaining])?;
    let next = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("diagnosticsRunStoresNext"),
        "",
        step,
    )?;
    call_method(c, store, "run", &[context, next])
}

/// A store run's continuation, which the entered store calls.
pub(crate) fn run_stores_next(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let step = c.host_function_data()?;
    let run = get(c, step, "run")?;
    let remaining = get(c, step, "remaining")?;
    let remaining = c
        .rooted_value(remaining)
        .and_then(|value| value.as_number())
        .unwrap_or_default();
    run_stores_from(c, run, remaining as usize)
}
