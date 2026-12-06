//! The argument and frame-local reads: `arguments.length`, the argument at an index, the forwarded arguments of
//! `f.apply(t, arguments)`, and a local slot.
use super::*;

/// The argument count of the function `cx` is in (`Argc`): `None` where no call has reached it.
fn argument_count(cx: &Context<'_>) -> Result<Option<usize>, String> {
    match cx
        .functions
        .get(cx.function as usize)
        .and_then(Option::as_ref)
        .map(|kinds| kinds.argc)
    {
        Some(Argc::Count(count)) => Ok(Some(count)),
        Some(Argc::Varies) => {
            Err("an arguments read of a function its calls pass several counts to".into())
        }
        Some(Argc::Unset) | None => Ok(None),
    }
}
/// `f.apply(t, arguments)` (`CallForwardingArguments`) of a closure `f`: `f`'s call with `t` as `this` and the
/// arguments the function was called with, its parameters at its count (a constant of each copy, `Argc`).
pub(in crate::aot::residual) fn forwarding_call(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
    out: &mut super::kinds::Out,
) -> Result<Val, String> {
    let function = match register(state, instruction.register_b())? {
        Val::Apply(function) => cx.bodies.callee(cx.function, pc, function),
        Val::Unset => return Ok(Val::Unset),
        other => return Err(format!("a forwarding call of {other:?}")),
    };
    let Some(arguments) = forwarded_arguments(cx, function)? else {
        return Ok(Val::Unset);
    };
    let window = instruction.call_window();
    let this = match (reads_this(cx, function), window.count) {
        (false, _) => Val::Undefined,
        (true, 0) => return Err("a forwarding call with no receiver".into()),
        (true, _) => register(state, window.base)?,
    };
    out.calls
        .push((function, arguments, this, Some((cx.function, pc as u32))));
    Ok(returns_of(cx, function))
}

/// The kinds a forwarding call in the function `cx` is in passes `function` (`FunctionKinds::forwarded_count`): its
/// parameters at the count it forwards; `None` where no call has reached it.
fn forwarded_arguments(cx: &Context<'_>, function: u32) -> Result<Option<Vec<Val>>, String> {
    let Some(known) = cx
        .functions
        .get(cx.function as usize)
        .and_then(Option::as_ref)
    else {
        return Ok(None);
    };
    let count = match (known.argc, known.forwarded_count(cx.bodies, function)) {
        (Argc::Unset, _) => return Ok(None),
        (_, Some(count)) => count,
        (_, None) => {
            return Err(
                "a forwarding call of a function that reads arguments at several counts".into(),
            );
        }
    };
    Ok(Some(
        known
            .params
            .get(..count)
            .ok_or("an argument past the parameters")?
            .to_vec(),
    ))
}

/// `ArgumentsLength`: the count the function's calls pass, a constant of each copy (`group_by_count`).
pub(super) fn arguments_length(cx: &Context<'_>) -> Result<Val, String> {
    Ok(match argument_count(cx)? {
        Some(count) => Val::Int(IntRange::singleton(count as i64)),
        None => Val::Unset,
    })
}

/// `ArgumentGet` at an index the analysis bounds within the count: the join of the parameters it may read (each
/// positional argument is one of the function's parameters).
pub(super) fn argument_get(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Result<Val, String> {
    let Some(count) = argument_count(cx)? else {
        return Ok(Val::Unset);
    };
    let index = match register(state, instruction.register_b())? {
        Val::Int(index) => index,
        Val::Unset => return Ok(Val::Unset),
        other => return Err(format!("an argument index of {other:?}")),
    };
    if index.min < 0 || index.max >= count as i64 {
        return Err("an argument index the analysis does not bound by the count".into());
    }
    let params = &cx.functions[cx.function as usize]
        .as_ref()
        .ok_or("an argument read of no function")?
        .params;
    (index.min..=index.max).try_fold(Val::Unset, |joined, at| {
        let param = params
            .get(at as usize)
            .ok_or("an argument past the parameters")?;
        Ok(joined.join(param))
    })
}

/// The value of a local, which the frame holds past its registers.
pub(super) fn local(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Result<Val, String> {
    let slot = usize::from(quench_runtime::staged::window_slot(instruction.imm()));
    // A shared record's slot holds what any store wrote, its closures' too: the join of every store to it.
    if instruction.op().traits().has(Traits::ENV_LOCAL_LOAD) && cx.facts.is_boxed(cx.function) {
        return Ok(cx
            .facts
            .env
            .get(cx.function as usize)
            .and_then(|locals| locals.get(slot))
            .cloned()
            .unwrap_or(Val::Unset));
    }
    state
        .get(cx.registers + slot)
        .cloned()
        .ok_or_else(|| "a local past the frame".into())
}
