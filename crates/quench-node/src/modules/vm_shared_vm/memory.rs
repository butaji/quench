//! `vm.measureMemory`: Quench's heap as one estimate, resolved at once for an eager
//! measurement; a default one waits for a collection Quench does not report.
use super::args::{option_or, options_object, validate_one_of};
use crate::modules::js::{arg, Context};
use quench_runtime::{RootId, RootedError};

const MEASURE_MEMORY_WARNING: &str =
    "vm.measureMemory is an experimental feature and might change at any time";
/// `measureMemory`'s modes and executions, in Node's order; the first is the default.
const MEASURE_MODES: [&str; 2] = ["summary", "detailed"];
const MEASURE_EXECUTIONS: [&str; 2] = ["default", "eager"];
const EAGER_EXECUTION: &str = "eager";
const DETAILED_MODE: &str = "detailed";

/// `vm.measureMemory(options)`.
pub(crate) fn measure_memory(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::v8_shared_vm::warn_experimental_once(
        c,
        "\0warned:vm.measureMemory",
        MEASURE_MEMORY_WARNING,
    )?;
    let options = arg(c, args, 0);
    let options = options_object(c, options)?;
    let (mode, execution) = measure_options(c, options)?;
    let promise = c.pending_promise_rooted()?;
    if execution == EAGER_EXECUTION {
        let result = eager_result(c, mode)?;
        c.resolve_promise_rooted(promise, result)?;
    }
    Ok(promise)
}

/// The validated `mode` and `execution` of a `measureMemory` call, defaults applied.
fn measure_options(
    c: &mut Context<'_>,
    options: Option<RootId>,
) -> Result<(&'static str, &'static str), RootedError> {
    let default_mode = c.string_rooted(MEASURE_MODES[0]);
    let mode = option_or(c, options, "mode", default_mode)?;
    let default_execution = c.string_rooted(MEASURE_EXECUTIONS[0]);
    let execution = option_or(c, options, "execution", default_execution)?;
    let mode = validate_one_of(c, mode, "options.mode", &MEASURE_MODES)?;
    let execution = validate_one_of(c, execution, "options.execution", &MEASURE_EXECUTIONS)?;
    Ok((mode, execution))
}

/// The result of an eager measurement: the heap's used bytes, as the requested `mode` shows.
fn eager_result(c: &mut Context<'_>, mode: &str) -> Result<RootId, RootedError> {
    let used = c.heap_memory_composition().used_bytes() as f64;
    let result = c.object_rooted()?;
    let total = measurement(c, used)?;
    c.assign_named_property_rooted(result, quench_runtime::static_name!("total"), total)?;
    if mode == DETAILED_MODE {
        let current = measurement(c, used)?;
        c.assign_named_property_rooted(result, quench_runtime::static_name!("current"), current)?;
        let other = c.array_rooted(&[])?;
        c.assign_named_property_rooted(result, quench_runtime::static_name!("other"), other)?;
    }
    Ok(result)
}

/// A `{ jsMemoryEstimate, jsMemoryRange }` measurement of `used` bytes.
fn measurement(c: &mut Context<'_>, used: f64) -> Result<RootId, RootedError> {
    let result = c.object_rooted()?;
    let estimate = c.number(used);
    c.assign_named_property_rooted(result, quench_runtime::static_name!("jsMemoryEstimate"), estimate)?;
    let range = c.array_rooted(&[estimate, estimate])?;
    c.assign_named_property_rooted(result, quench_runtime::static_name!("jsMemoryRange"), range)?;
    Ok(result)
}
