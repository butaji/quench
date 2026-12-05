//! What an instruction may raise in the kinds it runs under: its callees' throws, its faults and its unbound names.
use super::*;

/// Whether `instruction` may raise in the kinds `state`: a named field read or write of an object that may be
/// `null`, whose fault is the TypeError (`super::super::heap::NULL_FAULT_BYTES`).
fn raising(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> bool {
    faulting_object(cx, state, instruction).is_some()
}

/// The object a field read or write of `instruction` faults on where it may be null: its frame slot (`None` for
/// `this`) and kind.
pub(in crate::aot::residual) fn faulting_object(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Option<(Option<usize>, Val)> {
    let maybe_null = |kind: &Val| {
        matches!(
            kind,
            Val::Ref(_)
                | Val::Nullish(_)
                | Val::Null
                | Val::Closures(_, true)
                | Val::Union(_, true)
        )
    };
    let op = instruction.op();
    let slot = if op.immediate_role() == quench_runtime::bytecode::ImmediateRole::FieldLookup {
        let Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) =
            instruction.field_lookup()
        else {
            return None;
        };
        match (base.register_index(), base.local_index()) {
            (Some(register), _) => Some(usize::from(register)),
            (None, Some(slot)) => Some(cx.registers + usize::from(slot)),
            (None, None) => None,
        }
    } else if op.traits().has(Traits::OWN_FIELD_WRITE) {
        super::super::heap::written_object(instruction).map(usize::from)
    } else {
        return None;
    };
    let kind = match slot {
        Some(slot) => state.get(slot)?,
        None => cx.this,
    };
    maybe_null(kind).then(|| (slot, kind.clone()))
}

/// The functions a call or construction at `pc` may run, as the callee register's kind names them (none for a
/// host function, which raises nothing the image admits); `None` where the kinds do not name them.
pub(in crate::aot::residual) fn called(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
) -> Option<Vec<u32>> {
    if instruction.op().control_flow_layout() != quench_runtime::bytecode::ControlFlowLayout::Call {
        return Some(Vec::new());
    }
    match state.get(usize::from(instruction.register_b()))? {
        Val::Closure(function)
        | Val::Bound(function)
        | Val::Invoke(function)
        | Val::Apply(function) => Some(vec![*function]),
        Val::Closures(functions, _) => Some(functions.to_vec()),
        Val::Method(atom) => super::super::union::targets(cx, state, pc, instruction, *atom)
            .ok()
            .map(|targets| super::super::union::callees(&targets)),
        Val::Log
        | Val::Push(_)
        | Val::Pop(_)
        | Val::Join(_)
        | Val::MathFunction(_)
        | Val::Builtin(_)
        | Val::NumberMethod(_)
        | Val::CharCodeAt
        | Val::Constructor(_)
        | Val::Export(_)
        | Val::LineNext => Some(Vec::new()),
        // A callee no round has solved yet calls nothing so far, as its call answers nothing (`super::super::ops::call`).
        Val::Unset => Some(Vec::new()),
        _ => None,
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
pub(in crate::aot::residual) fn raised(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
) -> Result<Option<Val>, String> {
    let instruction = instruction.split_return().0;
    if quench_runtime::staged::Operation::<u64, ()>::is_throw(instruction) {
        return match register(state, instruction.register_a())? {
            Val::Failure => Ok(Some(Val::Failure)),
            Val::Unset => Ok(None),
            other => Err(format!("a throw of {other:?}")),
        };
    }
    if raises_unbound(instruction) {
        return Ok(Some(Val::Failure));
    }
    // A fault in a function that catches it goes to its handler by an explicit test (`Emitter::own_fault`); any
    // other leaves for its caller's handlers (`unwind::from_fault`).
    if raising(cx, state, instruction) {
        return Ok(Some(Val::Failure));
    }
    match called(cx, state, pc, instruction) {
        None => Ok(Some(Val::Failure)),
        Some(functions) => {
            super::super::stdin_lines::admitted(cx, state, pc, instruction, &functions)?;
            let thrown = super::super::union::thrown_by(cx, &functions);
            // A union's class with no method: the call throws the TypeError of calling `undefined`.
            let thrown = if super::super::union::not_callable(cx, state, pc, instruction) {
                thrown.join(&Val::Failure)
            } else {
                thrown
            };
            Ok((thrown != Val::Unset).then_some(thrown))
        }
    }
}
