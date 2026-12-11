//! The transfer of one instruction over a kinds state: what each opcode's operands and results are.
use super::*;


/// The value of `operand` in `state`.
pub(in crate::aot::residual) fn operand(cx: &Context<'_>, state: &[Val], operand: Operand) -> Result<Val, String> {
    match operand.kind() {
        Some(OperandKind::Register) => {
            let register = usize::from(
                operand
                    .register_index()
                    .ok_or("a register operand without its register")?,
            );
            state
                .get(register)
                .cloned()
                .ok_or_else(|| "a register past the frame".into())
        }
        Some(OperandKind::Constant) => Ok(constant(cx.program, usize::from(operand.payload()))),
        _ => Err("an operand that is neither a register nor a constant".into()),
    }
}

/// The kind of the Number `number`: an int32's singleton, NaN's Number, or any other's one-point interval.
pub(in crate::aot::residual) fn number_kind(number: f64) -> Val {
    match number {
        number if is_int32(number) => integer(number),
        number if number.is_nan() => Val::Number,
        number => Val::real(number, number, number == 0.0 && number.is_sign_negative()),
    }
}

/// The value of the program's constant `index`.
pub(in crate::aot::residual) fn constant(program: &ResidualProgram, index: usize) -> Val {
    match program.constants.get(index) {
        Some(Constant::Number(number)) => number_kind(*number),
        Some(Constant::String(text)) => Val::Text(text.clone().into()),
        Some(Constant::Undefined) => Val::Undefined,
        Some(Constant::Null) => Val::Null,
        Some(Constant::Boolean(value)) => Val::Bool(*value),
        _ => Val::Top,
    }
}

/// The kind of the int32 constant `number`: an int32 of that one value.
pub(super) fn integer(number: f64) -> Val {
    Val::Int(IntRange::singleton(number as i32))
}

/// Whether `number` is an int32 (and not -0).
pub(in crate::aot::residual) fn is_int32(number: f64) -> bool {
    number == f64::from(number as i32) && !(number == 0.0 && number.is_sign_negative())
}

/// Applies `instruction` at `pc` to `state`: the value it returns from the function, or `None`
/// where control goes on.
pub(in crate::aot::residual) fn transfer(
    cx: &Context<'_>,
    pc: usize,
    (instruction, performed): (WideInstruction, Option<&Operation<u64, ()>>),
    state: &mut [Val],
    rels: &LeTable,
    out: &mut Out,
) -> Result<Option<Val>, String> {
    let (instruction, returning) = instruction.split_return();
    if !returning && instruction.result_flags() != 0 {
        return Err(format!("{:?} with result flags", instruction.op()));
    }
    if let Some(()) = local(cx, instruction, state, out)? {
        return Ok(None);
    }
    for (register, kind) in crate::aot::residual::dynamic::assumed(cx, instruction, state).into_iter().flatten() {
        state[register] = kind;
    }
    // A read of a field through another reference than `this` may read `this`'s: what the activation stored there is
    // published first (`heap::this_home`).
    if let Some(quench_runtime::bytecode::FieldLookup::Atom { atom, .. }) =
        crate::aot::residual::heap::field_lookup_if_role(instruction)
    {
        if crate::aot::residual::heap::this_atom(instruction).is_none()
            && crate::aot::residual::heap::this_home(cx, atom).is_some()
        {
            crate::aot::residual::heap::publish(cx, state, &mut out.facts);
        }
    }
    // A named field write, a store's or a literal's definition (the catalog's field-write columns).
    if instruction.op().traits().has(Traits::OWN_FIELD_WRITE) {
        crate::aot::residual::heap::store_field(cx, state, instruction, &mut out.facts)?;
        return Ok(None);
    }
    // A capture's read and store (the catalog's capture columns).
    if instruction.op().traits().has(Traits::CAPTURE_STORE) {
        crate::aot::residual::heap::store_capture(cx, state, instruction, &mut out.facts)?;
        return Ok(None);
    }
    if instruction.op().traits().has(Traits::CAPTURE_LOAD) {
        let value = crate::aot::residual::heap::capture(cx, pc, state, instruction, &mut out.facts)?;
        *state
            .get_mut(usize::from(instruction.result_register()))
            .ok_or("a result past the frame")? = value.clone();
        return Ok(returning.then_some(value));
    }
    // A branch on a register's truthiness: a boolean's byte, or a truthiness the kind decides (`Val::truth`).
    if instruction.op().traits().has(Traits::TRUTHINESS_JUMP) {
        return match register(state, instruction.register_a())? {
            Val::Boolean | Val::StringProbe(_) | Val::Unset => Ok(None),
            kind if kind.truth().is_some() => Ok(None),
            // A word's truthiness is whether it is an address, not `null` (`closed`'s truthiness of a word).
            kind if kind.is_pointer() => Ok(None),
            // A number's is whether it is neither 0 nor NaN (an absent int32's NaN reads falsy, as `undefined` and `null` do).
            kind if kind.held_rank().is_some() => Ok(None),
            other => Err(format!("a branch on {other:?}")),
        };
    }
    let compare_jump = quench_runtime::staged::meaning_facts::is_compare_jump_operation(performed);
    // A constant array's elements are its program constants' kinds, joined as its definitions are (`heap::define_constants`).
    if let Some((_, quench_runtime::staged::Allocation::ConstArray { constant, count })) =
        quench_runtime::staged::Allocation::decode(instruction, &[])
    {
        crate::aot::residual::heap::define_constants(cx, pc, (constant, count), &mut out.facts)?;
    }
    // RequireObjectCoercible guards its operand and writes no result (its result register is a real register, 0):
    // an operand proved present folds away (`Emitter::decided`); any other may be `null` or `undefined`, which declines.
    if quench_runtime::staged::meaning_facts::is_require_object_coercible_operation(performed) {
        return match register(state, instruction.register_b())? {
            Val::Unset => Ok(None),
            kind if present(&kind) => Ok(None),
            other => Err(format!("RequireObjectCoercible of {other:?}")),
        };
    }
    // An iteration of standard input's lines (`stdin_lines::transfer`).
    match crate::aot::residual::stdin_lines::transfer(performed, instruction, state)? {
        Some(Some(value)) => {
            *state
                .get_mut(usize::from(instruction.result_register()))
                .ok_or("a result past the frame")? = value;
            return Ok(None);
        }
        Some(None) => return Ok(None),
        None => {}
    }
    crate::aot::residual::heap::observe_identity(cx, state, (instruction, compare_jump), &mut out.facts)?;
    let value = match instruction.op() {
        _ if is_return_opcode(instruction) => {
            return Ok(Some(register(state, instruction.register_a())?));
        }
        // A throw leaves the instruction for its handler, or the function (`raised`): control does not go on.
        _ if quench_runtime::staged::meaning_facts::is_throw_operation(performed) => {
            return Ok(None)
        }
        _ if is_jump_opcode(instruction) => return Ok(None),
        // A branch table (a dense `switch`) picks its entry by its int32 selector (`ops::value`'s case slot).
        _ if instruction.op().control_flow_layout()
            == quench_runtime::bytecode::ControlFlowLayout::BranchTable =>
        {
            return match register(state, instruction.register_a())? {
                Val::Unset => Ok(None),
                kind if kind.rank() == Some(RANK_INT32) => Ok(None),
                other => Err(format!("a branch table on {other:?}")),
            };
        }
        _ if compare_jump => {
            let operator = instruction.binary_operator_field();
            let (left, right) = (
                operand(cx, state, instruction.operand_b())?,
                operand(cx, state, instruction.operand_c())?,
            );
            if crate::aot::residual::ops::decided(cx.facts, operator, &left, &right).is_none()
                && !crate::aot::residual::ops::tested_by_value(cx.facts, operator, &left, &right)
            {
                crate::aot::residual::ops::comparison(operator, &left, &right)?;
            }
            return Ok(None);
        }
        _ if is_define_array_element_opcode(instruction) => {
            crate::aot::residual::heap::define_element(state, instruction, &mut out.facts)?;
            return Ok(None);
        }
        // An indexed store (the catalog's element-store column).
        _ if instruction.op().stores_element() => {
            crate::aot::residual::heap::store_element(cx, (pc, state), rels, instruction, &mut out.facts)?;
            return Ok(None);
        }
        _ if is_forwarding_call_opcode(instruction) => {
            crate::aot::residual::heap::called_out(cx, state, &mut out.facts);
            crate::aot::residual::ops::forwarding_call(cx, state, pc, instruction, out)?
        }
        _ if is_call_opcode(instruction) => {
            crate::aot::residual::heap::called_out(cx, state, &mut out.facts);
            crate::aot::residual::stdin_lines::stepped(state, instruction);
            crate::aot::residual::ops::call(cx, state, pc, instruction, out)?
        }
        _ if is_construct_opcode(instruction) => {
            crate::aot::residual::heap::called_out(cx, state, &mut out.facts);
            crate::aot::residual::heap::construct(cx, pc, state, instruction, (&mut out.calls, &mut out.facts))?
        }
        // A closure of a function whose maker keeps a record holds the record's address (`Facts::bound`).
        _ if is_make_closure_opcode(instruction) => {
            out.facts.parents[instruction.imm() as usize] = Some(cx.function);
            match cx.facts.records(cx.function) {
                true => Val::Bound(instruction.imm()),
                false => Val::Closure(instruction.imm()),
            }
        }
        _ if crate::aot::residual::heap::object_literal(instruction).is_some() => {
            crate::aot::residual::heap::define_literal(cx, pc, state, instruction, &mut out.facts)?
        }
        _ => {
            let value = crate::aot::residual::ops::value(cx, (pc, performed), instruction, state, rels)?;
            match crate::aot::residual::heap::this_atom(instruction) {
                Some(atom) => crate::aot::residual::heap::forwarded(cx, state, atom, value),
                None => value,
            }
        }
    };
    // A returning instruction defines its result register too: a row's step writes it there, and the return reads it.
    // The write ends the bounds that held to the register's last value.
    unbind(state, usize::from(instruction.result_register()));
    *state
        .get_mut(usize::from(instruction.result_register()))
        .ok_or("a result past the frame")? = value.clone();
    Ok(returning.then_some(value))
}

/// Applies a store to a local slot or the opening of its temporal dead zone (the catalog's slot columns:
/// `Traits::STORES_LOCAL_SLOT`, `TDZ_INITIALIZE`) to `state`, whose slots past the registers are the frame's
/// locals: a store copies its register's kind into the slot (and into its result register where it has
/// one), and an environment local's store joins the kind into the environment its captures read. A slot in
/// its dead zone holds nothing (`Unset`): no read reaches it there (`bytecode::Initialized`, which the
/// emitter's rows take). `None` for any other instruction.
pub(super) fn local(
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
        unbind(state, usize::from(result));
        *state
            .get_mut(usize::from(result))
            .ok_or("a result past the frame")? = value.clone();
    }
    unbind(state, cx.registers + slot);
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
            | Val::Log
            | Val::LogBind
    )
}

/// The value of `register` in `state`, which must be defined.
pub(in crate::aot::residual) fn register(state: &[Val], register: u16) -> Result<Val, String> {
    match state.get(usize::from(register)) {
        Some(Val::Top) => Err(format!(
            "register {register} holds values of different kinds"
        )),
        Some(value) => Ok(value.clone()),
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
pub(super) fn raised(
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
    if raises_unbound(instruction) || raising(cx, state, instruction) {
        return Ok(Some(Val::Failure));
    }
    match called(cx, state, pc, instruction) {
        None => Ok(Some(Val::Failure)),
        Some(functions) => {
            crate::aot::residual::stdin_lines::admitted(cx, state, pc, instruction, &functions)?;
            let mut thrown = crate::aot::residual::union::thrown_by(cx, &functions);
            // A union's class with no method: the call throws the TypeError of calling `undefined`.
            if crate::aot::residual::union::not_callable(cx, state, pc, instruction) {
                thrown = thrown.join(&Val::Failure);
            }
            Ok((thrown != Val::Unset).then_some(thrown))
        }
    }
}
