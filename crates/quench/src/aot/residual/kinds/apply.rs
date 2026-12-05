//! The transfer of each instruction over a register state (`transfer`): the effects and values an instruction applies.
use super::*;

/// The value of `operand` in `state`.
pub(in crate::aot::residual) fn operand(
    cx: &Context<'_>,
    state: &[Val],
    operand: Operand,
) -> Result<Val, String> {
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

/// The value of the program's constant `index`.
pub(in crate::aot::residual) fn constant(program: &ResidualProgram, index: usize) -> Val {
    match program.constants.get(index) {
        Some(Constant::Number(number)) if is_int32(*number) => integer(*number),
        Some(Constant::Number(number)) if number.is_nan() => Val::Number,
        Some(Constant::Number(number)) => Val::real(
            *number,
            *number,
            *number == 0.0 && number.is_sign_negative(),
        ),
        Some(Constant::String(text)) => Val::Text(text.clone()),
        Some(Constant::Undefined) => Val::Undefined,
        Some(Constant::Null) => Val::Null,
        Some(Constant::Boolean(value)) => Val::Bool(*value),
        _ => Val::Top,
    }
}

/// The kind of the int32 constant `number`: an int32 of that one value.
fn integer(number: f64) -> Val {
    Val::Int(IntRange::singleton(number as i32))
}

/// Whether `number` is an int32 (and not -0).
pub(in crate::aot::residual) fn is_int32(number: f64) -> bool {
    number == f64::from(number as i32) && !(number == 0.0 && number.is_sign_negative())
}

/// Applies `instruction` at `pc` to `state`: the value it returns from the function, or `None` where control goes on.
// HAND-WRITTEN [op JumpBinaryFalse; dispatches per opcode or row]
// Why: dispatches per opcode to move residual state across the Call, Construct, Jump and other rows.
// Delete by: a transfer query on the staged row (staged/effects.rs) should drive the state, and the per-kind arms go.
pub(in crate::aot::residual) fn transfer(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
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
    publish_this_read(cx, state, instruction, out);
    match settle_or_define(cx, pc, (instruction, returning), state, rels, out)? {
        Transfer::Done(answer) => Ok(answer),
        Transfer::Defined(value) => {
            // A returning instruction defines its result register too: a row's step writes it there, and the return reads it.
            // The write ends the bounds that held to the register's last value.
            unbind(state, usize::from(instruction.result_register()));
            set_result(state, instruction, value.clone())?;
            Ok(returning.then_some(value))
        }
    }
}

/// What an instruction's transfer leaves: the function's answer, with the state as the instruction left it, or the value
/// its result register takes (`Defined`), which a returning instruction also answers.
enum Transfer {
    Done(Option<Val>),
    Defined(Val),
}

/// The transfer's effects in order: the stores, guards and standard input that end it (`guard_effects`), then the
/// instructions that end control (`control`), else the value the instruction defines (`produce`).
fn settle_or_define(
    cx: &Context<'_>,
    pc: usize,
    (instruction, returning): (WideInstruction, bool),
    state: &mut [Val],
    rels: &LeTable,
    out: &mut Out,
) -> Result<Transfer, String> {
    if let Some(done) = guard_effects(cx, pc, (instruction, returning), state, out)? {
        return Ok(done);
    }
    super::super::heap::observe_identity(cx, state, instruction, &mut out.facts)?;
    if let Some(done) = control(cx, pc, instruction, state, rels, out)? {
        return Ok(done);
    }
    produce(cx, pc, instruction, state, rels, out).map(Transfer::Defined)
}

/// The effects that end the transfer before control: a field or capture store or load, a truthiness branch, a
/// RequireObjectCoercible guard and standard input's lines. A constant array's definitions go on past them.
fn guard_effects(
    cx: &Context<'_>,
    pc: usize,
    (instruction, returning): (WideInstruction, bool),
    state: &mut [Val],
    out: &mut Out,
) -> Result<Option<Transfer>, String> {
    if let Some(done) = storage(cx, instruction, returning, state, out)? {
        return Ok(Some(done));
    }
    if let Some(done) = truthiness(instruction, state)? {
        return Ok(Some(done));
    }
    define_constant_array(cx, pc, instruction, out)?;
    if let Some(done) = coercible(instruction, state)? {
        return Ok(Some(done));
    }
    lines(instruction, state)
}

/// The field and capture stores and loads. A store ends the transfer; a capture load defines its result register, which it
/// answers where the instruction returns. `None` for any other instruction.
fn storage(
    cx: &Context<'_>,
    instruction: WideInstruction,
    returning: bool,
    state: &mut [Val],
    out: &mut Out,
) -> Result<Option<Transfer>, String> {
    let traits = instruction.op().traits();
    if traits.has(Traits::OWN_FIELD_WRITE) {
        super::super::heap::store_field(cx, state, instruction, &mut out.facts)?;
        return Ok(Some(Transfer::Done(None)));
    }
    if traits.has(Traits::CAPTURE_STORE) {
        super::super::heap::store_capture(cx, state, instruction, &mut out.facts)?;
        return Ok(Some(Transfer::Done(None)));
    }
    if traits.has(Traits::CAPTURE_LOAD) {
        let value = super::super::heap::capture(cx, state, instruction, &mut out.facts)?;
        set_result(state, instruction, value.clone())?;
        return Ok(Some(Transfer::Done(returning.then_some(value))));
    }
    Ok(None)
}

/// A branch on a register's truthiness: a boolean's byte, or a truthiness the kind decides (`Val::truth`). A word's is
/// whether it is an address, a number's whether it is neither 0 nor NaN. `None` for any other instruction.
fn truthiness(instruction: WideInstruction, state: &[Val]) -> Result<Option<Transfer>, String> {
    if !instruction.op().traits().has(Traits::TRUTHINESS_JUMP) {
        return Ok(None);
    }
    match register(state, instruction.register_a())? {
        Val::Boolean | Val::Unset => {}
        kind if kind.truth().is_some() => {}
        // A word's truthiness is whether it is an address, not `null` (`closed`'s truthiness of a word).
        kind if kind.is_pointer() => {}
        // A number's is whether it is neither 0 nor NaN (an absent int32's NaN reads falsy, as `undefined` and `null` do).
        kind if kind.held_rank().is_some() => {}
        other => return Err(format!("a branch on {other:?}")),
    }
    Ok(Some(Transfer::Done(None)))
}

/// A constant array's elements are its program constants' kinds, joined as its definitions are (`super::super::heap::define_constants`).
fn define_constant_array(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    out: &mut Out,
) -> Result<(), String> {
    if let Some((_, quench_runtime::staged::Allocation::ConstArray { constant, count })) =
        quench_runtime::staged::Allocation::decode(instruction, &[])
    {
        super::super::heap::define_constants(cx, pc, (constant, count), &mut out.facts)?;
    }
    Ok(())
}

/// RequireObjectCoercible guards its operand and writes no result (its result register is a real register, 0): an operand
/// proved present folds away (`Emitter::decided`); any other may be `null` or `undefined`, which declines.
fn coercible(instruction: WideInstruction, state: &[Val]) -> Result<Option<Transfer>, String> {
    if !quench_runtime::staged::meaning::is_require_object_coercible(instruction) {
        return Ok(None);
    }
    match register(state, instruction.register_b())? {
        Val::Unset => Ok(Some(Transfer::Done(None))),
        kind if present(&kind) => Ok(Some(Transfer::Done(None))),
        other => Err(format!("RequireObjectCoercible of {other:?}")),
    }
}

/// An iteration of standard input's lines (`super::super::stdin_lines::transfer`): its line is written to the result register, and the
/// transfer ends.
fn lines(instruction: WideInstruction, state: &mut [Val]) -> Result<Option<Transfer>, String> {
    match super::super::stdin_lines::transfer(instruction, state)? {
        Some(Some(value)) => {
            set_result(state, instruction, value)?;
            Ok(Some(Transfer::Done(None)))
        }
        Some(None) => Ok(Some(Transfer::Done(None))),
        None => Ok(None),
    }
}

/// Writes `value` to the result register of `instruction`, which must lie in the frame.
fn set_result(state: &mut [Val], instruction: WideInstruction, value: Val) -> Result<(), String> {
    *state
        .get_mut(usize::from(instruction.result_register()))
        .ok_or("a result past the frame")? = value;
    Ok(())
}

/// The instructions that end control here: a return answers its register, a throw or a jump ends the transfer, and the
/// branches (`branch_or_compare`) and the stores (`stores`) end it once they have their effects.
fn control(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    state: &mut [Val],
    rels: &LeTable,
    out: &mut Out,
) -> Result<Option<Transfer>, String> {
    if is_return_opcode(instruction) {
        return Ok(Some(Transfer::Done(Some(register(
            state,
            instruction.register_a(),
        )?))));
    }
    if quench_runtime::staged::Operation::<u64, ()>::is_throw(instruction)
        || is_jump_opcode(instruction)
    {
        return Ok(Some(Transfer::Done(None)));
    }
    if let Some(done) = branch_or_compare(cx, state, instruction)? {
        return Ok(Some(done));
    }
    stores(cx, pc, state, rels, instruction, out)
}

/// A dense `switch`'s branch table picks its entry by its int32 selector (`super::super::ops::value`'s case slot), and a comparison jump
/// checks its operands (`compare_branch`); both end control. `None` for any other instruction.
fn branch_or_compare(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Result<Option<Transfer>, String> {
    if instruction.op().control_flow_layout()
        == quench_runtime::bytecode::ControlFlowLayout::BranchTable
    {
        return match register(state, instruction.register_a())? {
            Val::Unset => Ok(Some(Transfer::Done(None))),
            kind if kind.rank() == Some(RANK_INT32) => Ok(Some(Transfer::Done(None))),
            other => Err(format!("a branch table on {other:?}")),
        };
    }
    if quench_runtime::staged::meaning::is_jump_binary_false(instruction) {
        compare_branch(cx, state, instruction)?;
        return Ok(Some(Transfer::Done(None)));
    }
    Ok(None)
}

/// The operands of a comparison jump, which `super::super::ops::comparison` checks unless `super::super::ops::decided_comparison` decides it.
fn compare_branch(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Result<(), String> {
    let operator = instruction.binary_operator_field();
    let (left, right) = (
        operand(cx, state, instruction.operand_b())?,
        operand(cx, state, instruction.operand_c())?,
    );
    if super::super::ops::decided_comparison(operator, &left, &right).is_none() {
        super::super::ops::comparison(operator, &left, &right)?;
    }
    Ok(())
}

/// The array-element definitions and indexed stores, which end the transfer; an element store checks its base through the
/// relations `rels`. `None` for any other instruction.
fn stores(
    cx: &Context<'_>,
    pc: usize,
    state: &mut [Val],
    rels: &LeTable,
    instruction: WideInstruction,
    out: &mut Out,
) -> Result<Option<Transfer>, String> {
    if is_define_array_element_opcode(instruction) {
        super::super::heap::define_element(state, instruction, &mut out.facts)?;
    } else if instruction.op().stores_element() {
        super::super::heap::store_element(cx, (pc, state), rels, instruction, &mut out.facts)?;
    } else {
        return Ok(None);
    }
    Ok(Some(Transfer::Done(None)))
}

/// The value an instruction defines when it does not end control (`control`): a call's, a construction's, a closure's, an
/// object literal's, or the operator's (`super::super::ops::value`), forwarded past a `this` read (`super::super::heap::forwarded`).
fn produce(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    state: &mut [Val],
    rels: &LeTable,
    out: &mut Out,
) -> Result<Val, String> {
    if let Some(value) = calling(cx, pc, instruction, state, out)? {
        return Ok(value);
    }
    // A closure of a function whose maker keeps a record holds the record's address (`Facts::bound`).
    if is_make_closure_opcode(instruction) {
        out.facts.parents[instruction.imm() as usize] = Some(cx.function);
        return Ok(match cx.facts.records(cx.function) {
            true => Val::Bound(instruction.imm()),
            false => Val::Closure(instruction.imm()),
        });
    }
    if super::super::heap::object_literal(instruction).is_some() {
        return super::super::heap::define_literal(cx, pc, state, instruction, &mut out.facts);
    }
    let value = super::super::ops::value(cx, pc, instruction, state, rels)?;
    Ok(match super::super::heap::this_atom(instruction) {
        Some(atom) => super::super::heap::forwarded(cx, state, atom, value),
        None => value,
    })
}

/// A call, a forwarding call or a construction: the value it answers, after the heap publishes what the callee may have
/// written (`super::super::heap::called_out`). `None` for any other instruction.
fn calling(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    state: &mut [Val],
    out: &mut Out,
) -> Result<Option<Val>, String> {
    if is_forwarding_call_opcode(instruction) {
        super::super::heap::called_out(cx, state, &mut out.facts);
        return super::super::ops::forwarding_call(cx, state, pc, instruction, out).map(Some);
    }
    if is_call_opcode(instruction) {
        super::super::heap::called_out(cx, state, &mut out.facts);
        super::super::stdin_lines::stepped(state, instruction);
        return super::super::ops::call(cx, state, pc, instruction, out).map(Some);
    }
    if is_construct_opcode(instruction) {
        super::super::heap::called_out(cx, state, &mut out.facts);
        return super::super::heap::construct(
            cx,
            pc,
            state,
            instruction,
            (&mut out.calls, &mut out.facts),
        )
        .map(Some);
    }
    Ok(None)
}

/// A read of a field through another reference than `this` may read `this`'s: what the activation stored there is
/// published first (`super::super::heap::this_home`).
fn publish_this_read(
    cx: &Context<'_>,
    state: &mut [Val],
    instruction: WideInstruction,
    out: &mut Out,
) {
    if let Some(quench_runtime::bytecode::FieldLookup::Atom { atom, .. }) =
        super::super::heap::field_lookup_if_role(instruction)
    {
        if super::super::heap::this_atom(instruction).is_none()
            && super::super::heap::this_home(cx, atom).is_some()
        {
            super::super::heap::publish(cx, state, &mut out.facts);
        }
    }
}

/// Applies a store to a local slot or the opening of its temporal dead zone (the catalog's slot columns:
/// `Traits::STORES_LOCAL_SLOT`, `TDZ_INITIALIZE`) to `state`, whose slots past the registers are the frame's
/// locals: a store copies its register's kind into the slot (and into its result register where it has
/// one), and an environment local's store joins the kind into the environment its captures read. A slot in
/// its dead zone holds nothing (`Unset`): no read reaches it there (`bytecode::Initialized`, which the
/// emitter's rows take). `None` for any other instruction.
fn local(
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
