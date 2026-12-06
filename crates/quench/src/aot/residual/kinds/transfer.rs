//! The transfer of one instruction over the kinds of its state (`transfer`): its stores and guards, the rows that settle
//! without a value (`control`), the value it computes (`computed`), and the operands and constants the kinds read.
use super::*;
use crate::aot::residual::{heap, ops, stdin_lines};
use quench_runtime::bytecode::{ControlFlowLayout, FieldLookup};
use quench_runtime::staged::{Allocation, Operation, meaning_facts};

/// What `transfer` reads of one instruction: its place, the instruction without its return flag, whether it returns, the
/// operation it performs, and the relations its point holds.
#[derive(Clone, Copy)]
struct Site<'r> {
    pc: usize,
    instruction: WideInstruction,
    returning: bool,
    performed: Option<&'r Operation<u64, ()>>,
    rels: &'r LeTable,
}

/// How an instruction's transfer ends: with the answer `transfer` returns, once the instruction wrote what it writes
/// (`Settled`), or with the value its result register takes, which `transfer` writes after ending the bounds that held to
/// it (`Computed`).
enum Step {
    Settled(Option<Val>),
    Computed(Val),
}

/// Applies `instruction` at `pc` to `state`: the value it returns from the function, or `None` where control goes on.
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
    if local(cx, instruction, state, out)?.is_some() {
        return Ok(None);
    }
    publish_this_read(cx, instruction, state, out);
    let site = Site {
        pc,
        instruction,
        returning,
        performed,
        rels,
    };
    match settle(cx, site, state, out)? {
        Step::Settled(answer) => Ok(answer),
        Step::Computed(value) => {
            // A returning instruction defines its result register too: a row's step writes it there, and the return reads
            // it. The write ends the bounds that held to the register's last value.
            unbind(state, usize::from(instruction.result_register()));
            *state
                .get_mut(usize::from(instruction.result_register()))
                .ok_or("a result past the frame")? = value.clone();
            Ok(returning.then_some(value))
        }
    }
}

/// A read of a field through another reference than `this` may read `this`'s: what the activation stored there is
/// published first (`heap::this_home`).
fn publish_this_read(
    cx: &Context<'_>,
    instruction: WideInstruction,
    state: &mut [Val],
    out: &mut Out,
) {
    if let Some(FieldLookup::Atom { atom, .. }) = heap::field_lookup_if_role(instruction) {
        if heap::this_atom(instruction).is_none() && heap::this_home(cx, atom).is_some() {
            heap::publish(cx, state, &mut out.facts);
        }
    }
}

/// The effects an instruction has beyond its value, in the order the rows decide them: its stores and captures, its
/// guards, its constant array's definitions, the rows that settle without a value (`control`), and else its value
/// (`computed`).
fn settle(
    cx: &Context<'_>,
    site: Site<'_>,
    state: &mut [Val],
    out: &mut Out,
) -> Result<Step, String> {
    let instruction = site.instruction;
    if let Some(step) = store_or_capture(cx, site, state, out)? {
        return Ok(step);
    }
    if let Some(step) = truthiness_jump(state, instruction)? {
        return Ok(step);
    }
    define_constant_array(cx, site.pc, instruction, out)?;
    if let Some(step) = require_coercible(state, instruction, site.performed)? {
        return Ok(step);
    }
    if let Some(step) = stdin_step(state, instruction, site.performed)? {
        return Ok(step);
    }
    let compare_jump = meaning_facts::is_compare_jump_operation(site.performed);
    heap::observe_identity(cx, state, (instruction, compare_jump), &mut out.facts)?;
    match control(cx, site, compare_jump, state, out)? {
        Some(step) => Ok(step),
        None => computed(cx, site, state, out).map(Step::Computed),
    }
}

/// The stores and loads of fields and captures, which write their own results.
fn store_or_capture(
    cx: &Context<'_>,
    site: Site<'_>,
    state: &mut [Val],
    out: &mut Out,
) -> Result<Option<Step>, String> {
    let instruction = site.instruction;
    let traits = instruction.op().traits();
    if traits.has(Traits::OWN_FIELD_WRITE) {
        heap::store_field(cx, state, instruction, &mut out.facts)?;
        return Ok(Some(Step::Settled(None)));
    }
    // A capture's read and store (the catalog's capture columns).
    if traits.has(Traits::CAPTURE_STORE) {
        heap::store_capture(cx, state, instruction, &mut out.facts)?;
        return Ok(Some(Step::Settled(None)));
    }
    if traits.has(Traits::CAPTURE_LOAD) {
        let value = heap::capture(cx, state, instruction, &mut out.facts)?;
        *state
            .get_mut(usize::from(instruction.result_register()))
            .ok_or("a result past the frame")? = value.clone();
        return Ok(Some(Step::Settled(site.returning.then_some(value))));
    }
    Ok(None)
}

/// A branch on a register's truthiness: a boolean's byte, or a truthiness the kind decides (`Val::truth`), a word's
/// address (not `null`), or a number's (neither 0 nor NaN).
fn truthiness_jump(state: &[Val], instruction: WideInstruction) -> Result<Option<Step>, String> {
    if !instruction.op().traits().has(Traits::TRUTHINESS_JUMP) {
        return Ok(None);
    }
    match register(state, instruction.register_a())? {
        Val::Boolean | Val::Unset => Ok(Some(Step::Settled(None))),
        kind if kind.truth().is_some() => Ok(Some(Step::Settled(None))),
        // A word's truthiness is whether it is an address, not `null` (`closed`'s truthiness of a word).
        kind if kind.is_pointer() => Ok(Some(Step::Settled(None))),
        // A number's is whether it is neither 0 nor NaN (an absent int32's NaN reads falsy, as `undefined` and `null` do).
        kind if kind.held_rank().is_some() => Ok(Some(Step::Settled(None))),
        other => Err(format!("a branch on {other:?}")),
    }
}

/// A constant array's elements are its program constants' kinds, joined as its definitions are (`heap::define_constants`).
fn define_constant_array(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    out: &mut Out,
) -> Result<(), String> {
    if let Some((_, Allocation::ConstArray { constant, count })) =
        Allocation::decode(instruction, &[])
    {
        heap::define_constants(cx, pc, (constant, count), &mut out.facts)?;
    }
    Ok(())
}

/// RequireObjectCoercible guards its operand and writes no result (its result register is a real register, 0): an operand
/// proved present folds away (`Emitter::decided`); any other may be `null` or `undefined`, which declines.
fn require_coercible(
    state: &[Val],
    instruction: WideInstruction,
    performed: Option<&Operation<u64, ()>>,
) -> Result<Option<Step>, String> {
    if !meaning_facts::is_require_object_coercible_operation(performed) {
        return Ok(None);
    }
    match register(state, instruction.register_b())? {
        Val::Unset => Ok(Some(Step::Settled(None))),
        kind if present(&kind) => Ok(Some(Step::Settled(None))),
        other => Err(format!("RequireObjectCoercible of {other:?}")),
    }
}

/// An iteration of standard input's lines (`stdin_lines::transfer`), which writes its line where it has one.
fn stdin_step(
    state: &mut [Val],
    instruction: WideInstruction,
    performed: Option<&Operation<u64, ()>>,
) -> Result<Option<Step>, String> {
    match stdin_lines::transfer(performed, instruction, state)? {
        Some(Some(value)) => {
            *state
                .get_mut(usize::from(instruction.result_register()))
                .ok_or("a result past the frame")? = value;
            Ok(Some(Step::Settled(None)))
        }
        Some(None) => Ok(Some(Step::Settled(None))),
        None => Ok(None),
    }
}

/// The rows that end an instruction without a value of its own: a return (which answers its register), a throw, a jump,
/// a dense `switch`'s selector, a comparison's operands, and the element definitions and stores (`heap`).
fn control(
    cx: &Context<'_>,
    site: Site<'_>,
    compare_jump: bool,
    state: &mut [Val],
    out: &mut Out,
) -> Result<Option<Step>, String> {
    let instruction = site.instruction;
    if is_return_opcode(instruction) {
        let value = register(state, instruction.register_a())?;
        return Ok(Some(Step::Settled(Some(value))));
    }
    if meaning_facts::is_throw_operation(site.performed) || is_jump_opcode(instruction) {
        return Ok(Some(Step::Settled(None)));
    }
    if instruction.op().control_flow_layout() == ControlFlowLayout::BranchTable {
        branch_table(state, instruction)?;
        return Ok(Some(Step::Settled(None)));
    }
    if compare_jump {
        compare_operands(cx, state, instruction)?;
        return Ok(Some(Step::Settled(None)));
    }
    if is_define_array_element_opcode(instruction) {
        heap::define_element(state, instruction, &mut out.facts)?;
        return Ok(Some(Step::Settled(None)));
    }
    // An indexed store (the catalog's element-store column).
    if instruction.op().stores_element() {
        heap::store_element(cx, (site.pc, state), site.rels, instruction, &mut out.facts)?;
        return Ok(Some(Step::Settled(None)));
    }
    Ok(None)
}

/// A branch table (a dense `switch`) picks its entry by its int32 selector (`ops::value`'s case slot).
fn branch_table(state: &[Val], instruction: WideInstruction) -> Result<(), String> {
    match register(state, instruction.register_a())? {
        Val::Unset => Ok(()),
        kind if kind.rank() == Some(RANK_INT32) => Ok(()),
        other => Err(format!("a branch table on {other:?}")),
    }
}

/// A comparison's operands are checked as the comparison admits them (`ops::comparison`), unless the operator decides it
/// from them (`ops::decided_comparison`).
fn compare_operands(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Result<(), String> {
    let operator = instruction.binary_operator_field();
    let (left, right) = (
        operand(cx, state, instruction.operand_b())?,
        operand(cx, state, instruction.operand_c())?,
    );
    if ops::decided_comparison(operator, &left, &right).is_none() {
        ops::comparison(operator, &left, &right)?;
    }
    Ok(())
}

/// The value an instruction computes into its result register: a call's, a construct's, a closure's, a literal's, or the
/// kind its value row reads (`ops::value`), forwarded where it reads `this` (`heap::forwarded`).
fn computed(
    cx: &Context<'_>,
    site: Site<'_>,
    state: &mut [Val],
    out: &mut Out,
) -> Result<Val, String> {
    let (pc, instruction) = (site.pc, site.instruction);
    if is_forwarding_call_opcode(instruction) {
        heap::called_out(cx, state, &mut out.facts);
        return ops::forwarding_call(cx, state, pc, instruction, out);
    }
    if is_call_opcode(instruction) {
        heap::called_out(cx, state, &mut out.facts);
        stdin_lines::stepped(state, instruction);
        return ops::call(cx, state, pc, instruction, out);
    }
    if is_construct_opcode(instruction) {
        heap::called_out(cx, state, &mut out.facts);
        return heap::construct(cx, pc, state, instruction, (&mut out.calls, &mut out.facts));
    }
    if is_make_closure_opcode(instruction) {
        return Ok(make_closure(cx, instruction, &mut out.facts));
    }
    if heap::object_literal(instruction).is_some() {
        return heap::define_literal(cx, pc, state, instruction, &mut out.facts);
    }
    let value = ops::value(cx, (pc, site.performed), instruction, state, site.rels)?;
    Ok(match heap::this_atom(instruction) {
        Some(atom) => heap::forwarded(cx, state, atom, value),
        None => value,
    })
}

/// A closure of a function: its own, or of a function whose maker keeps a record, the record's address (`Facts::bound`).
fn make_closure(cx: &Context<'_>, instruction: WideInstruction, facts: &mut heap::Facts) -> Val {
    facts.parents[instruction.imm() as usize] = Some(cx.function);
    match cx.facts.records(cx.function) {
        true => Val::Bound(instruction.imm()),
        false => Val::Closure(instruction.imm()),
    }
}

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
fn integer(number: f64) -> Val {
    Val::Int(IntRange::singleton(number as i32))
}

/// Whether `number` is an int32 (and not -0).
pub(in crate::aot::residual) fn is_int32(number: f64) -> bool {
    number == f64::from(number as i32) && !(number == 0.0 && number.is_sign_negative())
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
