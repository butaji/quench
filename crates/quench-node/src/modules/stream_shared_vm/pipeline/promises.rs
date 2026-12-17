//! `stream/promises` `pipeline`: the callback form run with a promise for its settlement.

use crate::host::shared_vm::operation;
use quench_runtime::RootId;

use super::run;
use crate::modules::js::{arg, captures, closure, get, put, Context, Outcome};
use crate::modules::stream_shared_vm::utils::{is_iterable, is_node_stream};
use crate::modules::stream_shared_vm::{attempt, utils};

/// `pipeline(...streams[, options])` from `stream/promises`.
pub(crate) fn promises_pipeline(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let promise = c.pending_promise_rooted()?;
    let mut streams = args.to_vec();
    let mut options = c.undefined();
    if let Some(&last) = streams.last() {
        let options_like = c.truthy_rooted(last)?
            && matches!(
                c.value_type_rooted(last),
                Some(quench_runtime::ValueType::Object)
            )
            && !is_node_stream(c, last)?
            && !is_iterable(c, last, None)?
            && !utils::is_web_stream(c, last)?;
        if options_like {
            streams.pop();
            let signal = get(c, last, "signal")?;
            let end = get(c, last, "end")?;
            options = c.object_rooted()?;
            put(c, options, "signal", signal)?;
            put(c, options, "end", end)?;
        }
    }
    let streams = c.array_rooted(&streams)?;
    let callback = closure(
        c,
        operation!("streamPromisesPipelineSettle"),
        "",
        &[promise],
    )?;
    if let Err(thrown) = attempt(run(c, streams, callback, options))? {
        c.reject_promise_rooted(promise, thrown)?;
    }
    Ok(promise)
}

pub(crate) fn promises_pipeline_settle(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let [promise] = captures(c)?;
    let (error, value) = (arg(c, args, 0), arg(c, args, 1));
    if c.truthy_rooted(error)? {
        c.reject_promise_rooted(promise, error)?;
    } else {
        c.resolve_promise_rooted(promise, value)?;
    }
    Ok(c.undefined())
}
