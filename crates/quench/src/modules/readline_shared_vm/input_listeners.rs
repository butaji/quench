//! The listeners an interface adds to its input and output, and removes on close.

use super::slot::Slot;
use super::{call_slot, text, units_of};
use crate::modules::js::{
    Context, Outcome, arg, call_method, captures, get, get_slot, is_nullish, is_string,
};
use crate::modules::stream_shared_vm::{emit, remove_listener};
use quench_runtime::RootId;

/// The environment's leading entries are the input and output streams.
const INPUT_INDEX: usize = 0;
const OUTPUT_INDEX: usize = 1;
/// The environment's listeners follow the streams, one per event of the interface.
const FIRST_LISTENER: usize = 2;
/// A terminal interface also listens for `resize` on the output, at this entry.
const RESIZE_LISTENER: usize = 5;
/// The UTF-16 units of a surrogate half: a lone one leaves the line to be redrawn.
const SURROGATE_UNITS: std::ops::RangeInclusive<u16> = 0xd800..=0xdfff;

/// `onSelfClose*`: remove the listeners an interface added to its input and output.
pub(crate) fn detach(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let environment = c.host_function_data()?;
    let values = c.array_like_values_rooted(environment)?;
    let (input, output) = (values[INPUT_INDEX], values[OUTPUT_INDEX]);
    let terminal = values.len() > RESIZE_LISTENER;
    let events: &[&str] = if terminal {
        &["keypress", "error", "end"]
    } else {
        &["data", "error", "end"]
    };
    for (event, listener) in events.iter().zip(&values[FIRST_LISTENER..]) {
        remove_listener(c, input, event, *listener)?;
    }
    if terminal && !is_nullish(c, output) {
        remove_listener(c, output, "resize", values[RESIZE_LISTENER])?;
    }
    Ok(c.undefined())
}

pub(crate) fn input_error(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [interface] = captures(c)?;
    let error = arg(c, args, 0);
    emit(c, interface, "error", &[error])?;
    Ok(c.undefined())
}

pub(crate) fn input_data(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [interface] = captures(c)?;
    let data = arg(c, args, 0);
    call_slot(c, interface, Slot::NormalWrite, &[data])?;
    Ok(c.undefined())
}

pub(crate) fn input_end(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [interface] = captures(c)?;
    let rest = get_slot(c, interface, Slot::LineBuffer)?;
    if is_string(c, rest) && !units_of(c, rest)?.is_empty() {
        emit(c, interface, "line", &[rest])?;
    }
    call_method(c, interface, "close", &[])?;
    Ok(c.undefined())
}

pub(crate) fn input_term_end(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [interface] = captures(c)?;
    let line = get(c, interface, "line")?;
    if is_string(c, line) && !units_of(c, line)?.is_empty() {
        emit(c, interface, "line", &[line])?;
    }
    call_method(c, interface, "close", &[])?;
    Ok(c.undefined())
}

pub(crate) fn input_keypress(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [interface] = captures(c)?;
    let (s, key) = (arg(c, args, 0), arg(c, args, 1));
    call_slot(c, interface, Slot::TtyWrite, &[s, key])?;
    if c.truthy_rooted(key)? {
        let sequence = get(c, key, "sequence")?;
        if is_string(c, sequence) {
            let units = units_of(c, sequence)?;
            if units
                .first()
                .is_some_and(|unit| SURROGATE_UNITS.contains(unit))
            {
                call_slot(c, interface, Slot::RefreshLine, &[])?;
            }
        }
    }
    Ok(c.undefined())
}

pub(crate) fn output_resize(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [interface] = captures(c)?;
    call_slot(c, interface, Slot::RefreshLine, &[])?;
    Ok(c.undefined())
}

pub(crate) fn aborted(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [interface] = captures(c)?;
    call_method(c, interface, "close", &[])?;
    Ok(c.undefined())
}

pub(crate) fn unlisten_abort(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [signal, listener] = captures(c)?;
    let abort = text(c, "abort");
    call_method(c, signal, "removeEventListener", &[abort, listener])?;
    Ok(c.undefined())
}
