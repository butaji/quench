//! What an instruction may raise, and where it goes: the TypeError of a null object's field, the ReferenceError of an
//! unbound name, a call's callees' throws, and the handler that catches it.
use super::*;

/// Whether `instruction` may raise in the kinds `state`: a named field read or write of an object that may be
/// `null`, whose fault is the TypeError (`heap::NULL_FAULT_BYTES`).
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
        crate::aot::residual::heap::written_object(instruction).map(usize::from)
    } else {
        return None;
    };
    let kind = match slot {
        Some(slot) => state.get(slot)?,
        None => cx.this,
    };
    maybe_null(kind).then(|| (slot, kind.clone()))
}

/// Whether a call of `kind` runs no function the image admits: a host or builtin function, or a callee no round has solved
/// yet, which calls nothing so far, as its call answers nothing (`ops::call`).
fn calls_no_function(kind: &Val) -> bool {
    matches!(
        kind,
        Val::Log
            | Val::LogBind
            | Val::Push(_)
            | Val::Pop(_)
            | Val::Join(_)
            | Val::MathFunction(_)
            | Val::Builtin(_)
            | Val::NumberMethod(_)
            | Val::CharCodeAt
            | Val::CharAt
            | Val::Substr
            | Val::Constructor(_)
            | Val::Export(_)
            | Val::LineNext
            | Val::Unset
    )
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
        Val::Closures(functions, _) => Some(functions.get().to_vec()),
        Val::Method(atom) => {
            crate::aot::residual::union::targets(cx, state, pc, instruction, *atom)
                .ok()
                .map(|targets| crate::aot::residual::union::callees(&targets))
        }
        kind if calls_no_function(kind) => Some(Vec::new()),
        _ => None,
    }
}

/// Whether global name `atom` is one no binding of the engine's realm holds (`UNBOUND`).
pub(in crate::aot::residual) fn unbound(atom: u32) -> bool {
    UNBOUND.with(|cell| cell.borrow().contains(&atom))
}

/// Whether `instruction` reads a name no binding holds outside `typeof`: it raises that name's ReferenceError, and
/// nothing runs past it.
pub(in crate::aot::residual) fn raises_unbound(instruction: WideInstruction) -> bool {
    // The throwing name reads are the rows that decode under a proof of the name (`Operation::decode_load_name`).
    quench_runtime::staged::Operation::<(), ()>::decode_load_name(instruction, ()).is_some()
        && unbound(instruction.atom_index())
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
pub(super) fn raised(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    (instruction, operation): (WideInstruction, Option<&Operation<u64, ()>>),
) -> Result<Option<Val>, String> {
    let instruction = instruction.split_return().0;
    if quench_runtime::staged::meaning_facts::is_throw_operation(operation) {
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
            crate::aot::residual::stdin_lines::admitted(cx, state, pc, instruction, &functions)?;
            let thrown = crate::aot::residual::union::thrown_by(cx, &functions);
            // A union's class with no method: the call throws the TypeError of calling `undefined`.
            let thrown = if crate::aot::residual::union::not_callable(cx, state, pc, instruction) {
                thrown.join(&Val::Failure)
            } else {
                thrown
            };
            Ok((thrown != Val::Unset).then_some(thrown))
        }
    }
}
