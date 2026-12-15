//! `monitorEventLoopDelay` and the `ELDHistogram` it returns (`lib/internal/perf/
//! event_loop_delay.js`): a histogram that samples the delay between timer ticks while enabled.
use super::*;
use crate::host::shared_vm::operation;

/// The event loop delay histogram's bounds (`ELDHistogram`'s `Histogram::Options { 1000 }`)
/// and default sampling resolution in milliseconds.
const ELD_LOWEST: i64 = 1000;
const ELD_HIGHEST: i64 = i64::MAX;
const DEFAULT_RESOLUTION: f64 = 10.0;

/// `monitorEventLoopDelay(options)`: a histogram of the delays between timer ticks every
/// `options.resolution` milliseconds while enabled.
pub(crate) fn monitor_event_loop_delay(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let options = arg(c, args, 0);
    let options = if is_undefined(c, options) {
        c.object_rooted()?
    } else {
        options
    };
    validate_object(c, options, "options")?;
    let resolution = option_or(c, options, "resolution", DEFAULT_RESOLUTION)?;
    let maximum = c.number(MAX_SAFE_INTEGER as f64);
    crate::modules::util_shared_vm::validate_integer(
        c,
        resolution,
        "options.resolution",
        1.0,
        maximum,
    )?;
    let prototype = api_member(c, api::ELD_PROTOTYPE)?;
    let histogram = create(
        c,
        prototype,
        (ELD_LOWEST, ELD_HIGHEST, DEFAULT_FIGURES),
        false,
    )?;
    let record = record_of(c, histogram, "ELDHistogram")?;
    let disabled = c.boolean(false);
    put(c, record, "enabled", disabled)?;
    put(c, record, "resolution", resolution)?;
    Ok(histogram)
}

fn eld_record(c: &mut Context<'_>, receiver: RootId) -> Result<(RootId, bool), RootedError> {
    if let Some(record) = slot(c, receiver, api::HISTOGRAM_SLOT)? {
        let enabled = get(c, record, "enabled")?;
        if let Some(enabled) = c.rooted_value(enabled).and_then(|value| value.as_bool()) {
            return Ok((record, enabled));
        }
    }
    Err(invalid_this(c, "ELDHistogram"))
}

/// `enable()`: whether sampling started, its unreferenced timer recording each tick's delay.
pub(crate) fn eld_enable(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    let (record, enabled) = eld_record(c, receiver)?;
    if enabled {
        return Ok(c.boolean(false));
    }
    let yes = c.boolean(true);
    put(c, record, "enabled", yes)?;
    let tick = c.host_function_with_data(operation!("perfEldTick"), record)?;
    let resolution = get(c, record, "resolution")?;
    let timer =
        crate::modules::timers_shared_vm::schedule_timer(c, &[tick, resolution], true, false)?;
    put(c, record, "timer", timer)?;
    Ok(c.boolean(true))
}

/// `disable()`: whether sampling stopped.
pub(crate) fn eld_disable(c: &mut Context<'_>, receiver: RootId, _: &[RootId]) -> Outcome {
    let (record, enabled) = eld_record(c, receiver)?;
    if !enabled {
        return Ok(c.boolean(false));
    }
    let no = c.boolean(false);
    put(c, record, "enabled", no)?;
    let timer = get(c, record, "timer")?;
    let undefined = c.undefined();
    crate::modules::timers_shared_vm::clear_timer(c, undefined, &[timer])?;
    Ok(c.boolean(true))
}

pub(crate) fn eld_tick(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let record = c.host_function_data()?;
    let now = clock_ns(c);
    with_histogram(c, record, |histogram| histogram.record_delta(now))?;
    Ok(c.undefined())
}
