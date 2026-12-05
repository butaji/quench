//! The report signal (`--report-on-signal`): the listener that writes a report when the
//! configured signal arrives, and the `process` listeners that follow the `signal` and
//! `reportOnSignal` settings.
use super::api::write;
use super::header::Trigger;
use super::*;
use crate::modules::js::{Context, arg};
use crate::modules::keys::SIGNAL;
use quench_runtime::{RootId, RootedError};

/// The `builtin_cache` key of the report signal's listener.
const SIGNAL_LISTENER: &str = "\0node/process/report/signal";

/// `validateSignalName`: `ERR_UNKNOWN_SIGNAL`, hinting at capitals for a lowercase name.
pub(super) fn validate_signal(context: &mut Context<'_>, name: &str) -> Result<(), RootedError> {
    if crate::modules::process_signals_state::signal_number(name).is_some() {
        return Ok(());
    }
    let upper = name.to_uppercase();
    let hint = if crate::modules::process_signals_state::signal_number(&upper).is_some() {
        " (signals must use all capital letters)"
    } else {
        ""
    };
    let error = context.type_error_rooted(&format!("Unknown signal: {name}{hint}"))?;
    crate::modules::node_errors_shared_vm::decorate_type_error(
        context,
        error,
        crate::modules::codes::UNKNOWN_SIGNAL,
    )?;
    Err(context.throw(error))
}

fn build_signal_listener(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    context.host_function_named(
        crate::host::shared_vm::operation!("reportSignal"),
        "signalHandler",
    )
}

/// `addSignalHandler(sig)`: with `reportOnSignal`, listen for `sig`, or the configured signal.
pub(super) fn add_signal_listener(
    context: &mut Context<'_>,
    signal: Option<&str>,
) -> Result<(), RootedError> {
    if !flag(context, REPORT_ON_SIGNAL) {
        return Ok(());
    }
    let signal = signal.map_or_else(|| text(context, SIGNAL), str::to_owned);
    listen(context, "on", &signal)
}

/// `removeSignalHandler()`: stop listening for the configured signal.
pub(super) fn remove_signal_listener(context: &mut Context<'_>) -> Result<(), RootedError> {
    let signal = text(context, SIGNAL);
    if signal.is_empty() {
        return Ok(());
    }
    listen(context, "removeListener", &signal)
}

fn listen(context: &mut Context<'_>, method: &str, signal: &str) -> Result<(), RootedError> {
    let process = process(context)?;
    let listener = cached(context, SIGNAL_LISTENER, build_signal_listener)?;
    let function = context.get_named_property_rooted(process, method)?;
    let signal = context.string_rooted(signal);
    context.call_rooted(function, process, &[signal, listener])?;
    Ok(())
}

/// With `--report-on-signal`, the report signal's listener is installed before user code.
pub(crate) fn initialize_signal(context: &mut Context<'_>) -> Result<(), RootedError> {
    add_signal_listener(context, None)
}

/// The report signal's listener: a report for the signal it received.
pub(crate) fn signal_report(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let signal = arg(context, args, 0);
    let signal = context.to_string(signal)?;
    write(context, &signal, Trigger::Signal, None, None)?;
    Ok(context.undefined())
}
