//! `AbortSignal.any`: the composite signal that follows a sequence of source signals.

use super::*;
use crate::modules::node_errors_shared_vm::ensure;

fn append(
    c: &mut Context<'_>,
    state: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    let list = get(c, state, name)?;
    let push = get(c, list, "push")?;
    c.call_rooted(push, list, &[value])?;
    Ok(())
}

/// The `sequence<AbortSignal>` conversion's failure.
fn not_a_sequence(c: &mut Context<'_>) -> RootedError {
    match c.type_error_rooted("Value can not be converted to sequence.") {
        Ok(error) => match crate::modules::node_errors_shared_vm::decorate_type_error(
            c,
            error,
            crate::modules::codes::INVALID_ARG_TYPE,
        ) {
            Ok(()) => c.throw(error),
            Err(error) => error,
        },
        Err(error) => error,
    }
}

/// `AbortSignal.any(signals)`: a composite signal following the non-composite sources of
/// `signals`, aborted at once by the first already aborted one.
pub(crate) fn static_any(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let signals = arg(c, args, 0);
    let sources = signal_sequence(c, signals)?;
    validate_sources(c, &sources)?;
    let result = create_signal(c, None, true)?;
    let result_state = signal_slot(c, result)?;
    follow_sources(c, result, result_state, sources)?;
    Ok(result)
}

/// The signals of a `sequence<AbortSignal>` argument, read through its iterator.
fn signal_sequence(c: &mut Context<'_>, signals: RootId) -> Result<Vec<RootId>, RootedError> {
    ensure(
        !crate::modules::event_target_shared_vm::is_object_like(c, signals)?,
        || not_a_sequence(c),
    )?;
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let iterator_key = get(c, symbol, "iterator")?;
    let method = c.get_property_rooted(signals, iterator_key)?;
    ensure(!c.is_callable_rooted(method)?, || not_a_sequence(c))?;
    let iterator = c.iterator_rooted(signals)?;
    let mut sources = Vec::new();
    while let Some(signal) = c.iterator_step_rooted(&iterator)? {
        sources.push(signal);
    }
    Ok(sources)
}

/// Each source must be an AbortSignal; `signals[i]` names the offending element.
fn validate_sources(c: &mut Context<'_>, sources: &[RootId]) -> Result<(), RootedError> {
    for (index, &signal) in sources.iter().enumerate() {
        let name = format!("signals[{index}]");
        if is_undefined(c, signal) {
            return Err(crate::modules::util_shared_vm::argument_type_error(
                c,
                signal,
                &name,
                "AbortSignal",
            )?);
        }
        crate::modules::util_shared_vm::validate_abort_signal(c, signal, &name)?;
    }
    Ok(())
}

/// Follows each source in order; the first aborted one aborts the result and ends the walk.
fn follow_sources(
    c: &mut Context<'_>,
    result: RootId,
    result_state: RootId,
    sources: Vec<RootId>,
) -> Result<(), RootedError> {
    for signal in sources {
        if aborted(c, signal)? {
            let reason = get(c, signal, field::REASON)?;
            return abort(c, result, reason);
        }
        let Some(state) = slot(c, signal, SIGNAL_SLOT)? else {
            continue;
        };
        for source in composite_originals(c, signal, state)? {
            link_source(c, result, result_state, source)?;
        }
    }
    Ok(())
}

/// The sources a followed signal contributes: a composite contributes its own sources.
fn composite_originals(
    c: &mut Context<'_>,
    signal: RootId,
    state: RootId,
) -> Result<Vec<RootId>, RootedError> {
    if flag(c, state, field::COMPOSITE)? {
        values(c, state, field::SOURCES)
    } else {
        Ok(vec![signal])
    }
}

/// Records `source` on the result once, and the result as a dependent of `source`.
fn link_source(
    c: &mut Context<'_>,
    result: RootId,
    result_state: RootId,
    source: RootId,
) -> Result<(), RootedError> {
    if values(c, result_state, field::SOURCES)?
        .iter()
        .any(|&known| c.strict_equal_rooted(known, source).unwrap_or(false))
    {
        return Ok(());
    }
    append(c, result_state, field::SOURCES, source)?;
    let source_state = signal_slot(c, source)?;
    append(c, source_state, field::DEPENDENTS, result)
}
