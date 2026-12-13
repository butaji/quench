//! The kinds state's storage and its raises: local slots, the register and the handler of an instruction.
use super::*;

/// Applies a store to a local slot or the opening of its temporal dead zone (the catalog's slot columns:
/// `Traits::STORES_LOCAL_SLOT`, `TDZ_INITIALIZE`) to `state`, whose slots past the registers are the frame's
/// locals: a store copies its register's kind into the slot (and into its result register where it has
/// one), and an environment local's store joins the kind into the environment its captures read. A slot in
/// its dead zone holds nothing (`Unset`): no read reaches it there (`bytecode::Initialized`, which the
/// emitter's rows take). `None` for any other instruction.
pub(in crate::aot::residual::kinds) fn local(
    cx: &Context<'_>,
    instruction: WideInstruction,
    state: &mut [Val],
    out: &mut Out,
) -> Result<Option<()>, String> {
    let traits = instruction.op().traits();
    let value = if traits.has(Traits::STORES_LOCAL_SLOT) {
        register(state, instruction.register_a())?
    } else if traits.has(Traits::TDZ_INITIALIZE) {
        Val::Unset
    } else {
        return Ok(None);
    };
    let slot = usize::from(quench_runtime::staged::window_slot(instruction.imm()));
    if traits.has(Traits::ENV_LOCAL_ACCESS) {
        out.facts.store_env(cx.function, slot, &value);
    }
    if let Some(result) = traits
        .has(Traits::STORES_LOCAL_SLOT)
        .then(|| instruction.optional_register_b())
        .flatten()
    {
        unbind(&cx.facts.run, state, usize::from(result));
        *state
            .get_mut(usize::from(result))
            .ok_or("a result past the frame")? = value;
    }
    unbind(&cx.facts.run, state, cx.registers + slot);
    *state
        .get_mut(cx.registers + slot)
        .ok_or("a local past the frame")? = value;
    Ok(Some(()))
}

/// Whether a value of this kind is never `null` or `undefined`: an object, an array, a string, a closure, a boolean or
/// a Number.
pub(in crate::aot::residual) fn present(kind: &Val) -> bool {
    matches!(
        kind,
        Val::Object(_)
            | Val::Array(..)
            | Val::Arrays(_)
            | Val::Int(_)
            | Val::Number
            | Val::Real(..)
            | Val::Integer(_)
            | Val::Text(_)
            | Val::Concat(_)
            | Val::Str
            | Val::Bytes
            | Val::Closure(_)
            | Val::Bound(_)
            | Val::Bool(_)
            | Val::Boolean
            | Val::Date
            | Val::Process
            | Val::Math
            | Val::Console
            | Val::LuaGlobals
            | Val::Log
            | Val::LogBind
    )
}

/// The truthiness rule of branch `instruction`, as the runtime's row decodes it (`meaning_facts::jump_if_parts`).
pub(in crate::aot::residual) fn branch_rule(instruction: WideInstruction) -> TruthRule {
    quench_runtime::staged::meaning_facts::jump_if_parts(
        Operation::<u64, ()>::of(instruction).as_ref(),
    )
    .map_or(TruthRule::Coercive, |(.., rule)| rule)
}

/// The edge truthiness branch `instruction` takes where its register's kind in `state` decides it (`Val::truth_under`).
pub(in crate::aot::residual) fn branch_truth(
    state: &[Val],
    instruction: WideInstruction,
) -> Result<Option<bool>, String> {
    Ok(register(state, instruction.register_a())?.truth_under(branch_rule(instruction)))
}

/// The value of `register` in `state`, which must be defined.
pub(in crate::aot::residual) fn register(state: &[Val], register: u16) -> Result<Val, String> {
    match state.get(usize::from(register)) {
        Some(Val::Top) => Err(format!(
            "register {register} holds values of different kinds"
        )),
        Some(value) => Ok(*value),
        None => Err("a register past the frame".into()),
    }
}

/// The handler that protects the instruction at `pc` of `function`: the innermost whose range holds it.
pub(in crate::aot::residual) fn handler(
    function: &quench_runtime::bytecode::Function,
    pc: usize,
) -> Option<&quench_runtime::bytecode::Handler> {
    function
        .handlers
        .iter()
        .filter(|handler| (handler.start as usize..handler.end as usize).contains(&pc))
        .min_by_key(|handler| handler.end - handler.start)
}

/// What the instruction at `pc` may raise in the kinds `state`: a throw its error (only an error record is thrown
/// here), a call what its callees' throws join (any error where the kinds do not name them), a field read or write of
/// an object that may be `null` the TypeError (`raising`); `None` where it raises nothing.
pub(in crate::aot::residual::kinds) fn raised(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    (instruction, operation): (WideInstruction, Option<&Operation<u64, ()>>),
) -> Result<Option<Val>, String> {
    let instruction = instruction.split_return().0;
    // A trap restarts the run as the engine's: it raises nothing here.
    if crate::aot::residual::ops::traps(cx, state, instruction) {
        return Ok(None);
    }
    if quench_runtime::staged::meaning_facts::is_throw_operation(operation) {
        return match register(state, instruction.register_a())? {
            Val::Failure => Ok(Some(Val::Failure)),
            Val::Unset => Ok(None),
            other => Err(format!("a throw of {other:?}")),
        };
    }
    // A fault in a function that catches it goes to its handler by an explicit test (`Emitter::own_fault`); any
    // other leaves for its caller's handlers (`unwind::from_fault`).
    if cx.facts.run.raises_unbound(instruction) || raising(cx, state, instruction) {
        return Ok(Some(Val::Failure));
    }
    match called(cx, state, pc, instruction) {
        None => Ok(Some(Val::Failure)),
        Some(functions) => {
            crate::aot::residual::stdin_lines::admitted(cx, state, pc, instruction, &functions)?;
            let mut thrown = crate::aot::residual::union::thrown_by(cx, &functions);
            // A union's class with no method: the call throws the TypeError of calling `undefined`.
            if crate::aot::residual::union::not_callable(cx, state, pc, instruction) {
                thrown = thrown.join(&Val::Failure, &cx.facts.run.lattice);
            }
            Ok((thrown != Val::Unset).then_some(thrown))
        }
    }
}
