//! `eosWeb`: `finished` over a web stream, settled by its closed promise.

use crate::modules::node_errors_shared_vm::{ABORTED, AbortLayout, Cause, abort_error};
use super::*;
use crate::modules::js::captures;

/// `eosWeb(stream, options, callback)`: settle when the web stream's closed promise does.
pub(super) fn eos_web(
    c: &mut Context<'_>,
    record: RootId,
    stream: RootId,
    signal: RootId,
) -> Outcome {
    if c.truthy_rooted(signal)? {
        arm_signal(
            c,
            record,
            signal,
            crate::host::shared_vm::operation!("streamEosWebAbort"),
        )?;
    }
    let key = utils::registered_symbol(c, "nodejs.webstream.isClosedPromise")?;
    let closed = c.get_property_rooted(stream, key)?;
    let promise = get(c, closed, "promise")?;
    let resolver = closure(
        c,
        crate::host::shared_vm::operation!("streamEosWebSettled"),
        "",
        &[record],
    )?;
    let then = get(c, promise, "then")?;
    c.call_rooted(then, promise, &[resolver, resolver])?;
    let nop = intrinsic(c, |i| i.nop)?;
    Ok(nop)
}

pub(crate) fn web_settled(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [record] = captures(c)?;
    if !super::super::truthy_member(c, record, "aborted")? {
        let values = c.array_rooted(args)?;
        let deliver = closure(
            c,
            crate::host::shared_vm::operation!("streamEosWebDeliver"),
            "",
            &[record, values],
        )?;
        next_tick(c, deliver, &[])?;
    }
    Ok(c.undefined())
}

pub(crate) fn web_deliver(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record, values] = captures(c)?;
    let values = c.array_like_values_rooted(values)?;
    invoke(c, record, &values, false)?;
    Ok(c.undefined())
}

pub(crate) fn web_abort(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let [record, signal] = captures(c)?;
    put_bool(c, record, "aborted", true)?;
    let error = abort_error(c, ABORTED, AbortLayout::CauseFirst, Some(Cause::Reason(signal)), None)?;
    invoke(c, record, &[error], false)?;
    Ok(c.undefined())
}
