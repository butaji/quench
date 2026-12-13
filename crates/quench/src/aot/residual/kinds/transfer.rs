//! The transfer of one instruction over a kinds state: what each opcode's operands and results are.
use super::*;
use quench_runtime::staged::meaning_facts::made_closure_function;
#[path = "transfer/state.rs"]
mod state;
pub(in crate::aot::residual) use state::*;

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

/// The kind of the Number `number`: an int32's singleton, else its binary64's (`float_kind`).
pub(in crate::aot::residual) fn number_kind(number: f64) -> Val {
    match number {
        number if is_int32(number) => integer(number),
        number => float_kind(number),
    }
}

/// The kind of the binary64 `float`: NaN's Number, or any other's one-point interval.
fn float_kind(float: f64) -> Val {
    match float {
        float if float.is_nan() => Val::Number,
        float => Val::real(float, float, float == 0.0 && float.is_sign_negative()),
    }
}

/// The value of the program's constant `index`.
pub(in crate::aot::residual) fn constant(program: &ResidualProgram, index: usize) -> Val {
    match program.constants.get(index) {
        Some(Constant::Number(number)) => number_kind(*number),
        // The runtime's values of a Lua integer and float (`Vm::scalar_constant_value`): an exact integer is an int32
        // inline where it fits one (`Vm::exact_int64`), else a cell no kind names; a float is its binary64 as it is,
        // never an int32, since the integer is the other subtype.
        Some(Constant::ExactInt64(integer)) => i32::try_from(*integer)
            .map_or(Val::Top, |integer| Val::Int(IntRange::singleton(integer))),
        Some(Constant::Float64(float)) => float_kind(*float),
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

/// What one instruction does to the walk: the value it returns from the function (`Stop`, where `None` is control
/// going on), or the value its result register takes (`Write`).
enum Flow {
    Stop(Option<Val>),
    Write(Val),
}

/// The instruction at `pc` as the transfer reads it, with its operation's performed form and whether it is a
/// compare-jump.
#[derive(Clone, Copy)]
struct Site<'a> {
    pc: usize,
    instruction: WideInstruction,
    performed: Option<&'a Operation<u64, ()>>,
    compare_jump: bool,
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
    let site = Site {
        pc,
        instruction,
        performed,
        compare_jump: quench_runtime::staged::meaning_facts::is_compare_jump_operation(performed),
    };
    match apply_effect(cx, site, returning, state, rels, out)? {
        Flow::Stop(value) => Ok(value),
        Flow::Write(value) => {
            unbind(&cx.facts.run, state, usize::from(instruction.result_register()));
            write_result(state, instruction, value)?;
            Ok(returning.then_some(value))
        }
    }
}

/// Stores `value` in the result register of `instruction`.
fn write_result(state: &mut [Val], instruction: WideInstruction, value: Val) -> Result<(), String> {
    *state
        .get_mut(usize::from(instruction.result_register()))
        .ok_or("a result past the frame")? = value;
    Ok(())
}

/// The flow of `site` through its checks and its effects on the heap, then its control or its value.
fn apply_effect(
    cx: &Context<'_>,
    site: Site<'_>,
    returning: bool,
    state: &mut [Val],
    rels: &LeTable,
    out: &mut Out,
) -> Result<Flow, String> {
    let Site {
        instruction,
        compare_jump,
        ..
    } = site;
    if local(cx, instruction, state, out)?.is_some() {
        return Ok(Flow::Stop(None));
    }
    assume_and_publish(cx, instruction, state, out);
    if let Some(flow) = apply_memory(cx, site, returning, state, out)? {
        return Ok(flow);
    }
    if let Some(flow) = apply_checks(cx, site, state, out)? {
        return Ok(flow);
    }
    crate::aot::residual::heap::observe_identity(
        cx,
        state,
        (instruction, compare_jump),
        &mut out.facts,
    )?;
    if let Some(flow) = apply_control(cx, site, state, rels, out)? {
        return Ok(flow);
    }
    produce_value(cx, site, state, rels, out).map(Flow::Write)
}

/// Assigns the kinds the instruction's dynamic operands take, and publishes the activation's `this` where a field
/// read through another reference may read it.
fn assume_and_publish(
    cx: &Context<'_>,
    instruction: WideInstruction,
    state: &mut [Val],
    out: &mut Out,
) {
    for (register, kind) in crate::aot::residual::dynamic::assumed(cx, instruction, state)
        .into_iter()
        .flatten()
    {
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
}

/// The checks that end an instruction without a value: a truthiness branch, a RequireObjectCoercible, and a
/// standard input's line. A constant array's definition is recorded on the way.
fn apply_checks(
    cx: &Context<'_>,
    site: Site<'_>,
    state: &mut [Val],
    out: &mut Out,
) -> Result<Option<Flow>, String> {
    let (pc, instruction, performed) = (site.pc, site.instruction, site.performed);
    // A branch on a register's truthiness: a boolean's byte, or a truthiness the kind decides (`Val::truth`).
    if instruction.op().traits().has(Traits::TRUTHINESS_JUMP) {
        truthiness_jump(state, instruction)?;
        return Ok(Some(Flow::Stop(None)));
    }
    // A constant array's elements are its program constants' kinds, joined as its definitions are (`heap::define_constants`).
    if let Some((_, quench_runtime::staged::Allocation::ConstArray { constant, count })) =
        quench_runtime::staged::Allocation::decode(instruction, &[])
    {
        crate::aot::residual::heap::define_constants(cx, pc, (constant, count), &mut out.facts)?;
    }
    // RequireObjectCoercible guards its operand and writes no result (its result register is a real register, 0):
    // an operand proved present folds away (`Emitter::decided`); any other may be `null` or `undefined`, which declines.
    if quench_runtime::staged::meaning_facts::is_require_object_coercible_operation(performed) {
        require_present_operand(state, instruction)?;
        return Ok(Some(Flow::Stop(None)));
    }
    // An iteration of standard input's lines (`stdin_lines::transfer`).
    let Some(value) = crate::aot::residual::stdin_lines::transfer(performed, instruction, state)?
    else {
        return Ok(None);
    };
    if let Some(value) = value {
        write_result(state, instruction, value)?;
    }
    Ok(Some(Flow::Stop(None)))
}

/// The heap effects of a field write, a capture's store and its load (the catalog's field-write and capture
/// columns); `None` for any other instruction.
fn apply_memory(
    cx: &Context<'_>,
    site: Site<'_>,
    returning: bool,
    state: &mut [Val],
    out: &mut Out,
) -> Result<Option<Flow>, String> {
    let Site {
        pc, instruction, ..
    } = site;
    let traits = instruction.op().traits();
    if traits.has(Traits::OWN_FIELD_WRITE) {
        crate::aot::residual::heap::store_field(cx, state, instruction, &mut out.facts)?;
        Ok(Some(Flow::Stop(None)))
    } else if traits.has(Traits::CAPTURE_STORE) {
        crate::aot::residual::heap::store_capture(cx, state, instruction, &mut out.facts)?;
        Ok(Some(Flow::Stop(None)))
    } else if traits.has(Traits::CAPTURE_LOAD) {
        let value =
            crate::aot::residual::heap::capture(cx, pc, state, instruction, &mut out.facts)?;
        write_result(state, instruction, value)?;
        Ok(Some(Flow::Stop(returning.then_some(value))))
    } else {
        Ok(None)
    }
}

/// Checks a branch on a register's truthiness: whether the kind decides it. Under Lua's rule only a kind that decides
/// it and a boolean's byte branch; a word's or a number's test is ECMAScript's (`0`, `null`) and declines.
fn truthiness_jump(state: &[Val], instruction: WideInstruction) -> Result<(), String> {
    let coercive = branch_rule(instruction) == TruthRule::Coercive;
    match register(state, instruction.register_a())? {
        Val::Boolean | Val::Unset => Ok(()),
        _ if branch_truth(state, instruction)?.is_some() => Ok(()),
        kind if !coercive => Err(format!("a Lua branch on {kind:?}")),
        Val::StringProbe(_) => Ok(()),
        // A word's truthiness is whether it is an address, not `null` (`closed`'s truthiness of a word).
        kind if kind.is_pointer() => Ok(()),
        // A number's is whether it is neither 0 nor NaN (an absent int32's NaN reads falsy, as `undefined` and `null` do).
        kind if kind.held_rank().is_some() => Ok(()),
        other => Err(format!("a branch on {other:?}")),
    }
}

/// Checks the operand of a RequireObjectCoercible: it is proved present, or not yet defined.
fn require_present_operand(state: &[Val], instruction: WideInstruction) -> Result<(), String> {
    match register(state, instruction.register_b())? {
        Val::Unset => Ok(()),
        kind if present(&kind) => Ok(()),
        other => Err(format!("RequireObjectCoercible of {other:?}")),
    }
}

/// The control of `site`: a return's value, or the stop of a throw, a jump, a branch table or a compare-jump. `None`
/// for an instruction that goes on to its store or its value.
fn apply_control(
    cx: &Context<'_>,
    site: Site<'_>,
    state: &mut [Val],
    rels: &LeTable,
    out: &mut Out,
) -> Result<Option<Flow>, String> {
    let Site {
        instruction,
        performed,
        compare_jump,
        ..
    } = site;
    let flow = match instruction.op() {
        _ if is_return_opcode(instruction) => {
            Flow::Stop(Some(register(state, instruction.register_a())?))
        }
        // A throw leaves the instruction for its handler, or the function (`raised`): control does not go on.
        _ if quench_runtime::staged::meaning_facts::is_throw_operation(performed)
            || quench_runtime::staged::meaning_facts::is_jump_operation(performed) =>
        {
            Flow::Stop(None)
        }
        // A branch table (a dense `switch`) picks its entry by its int32 selector (`ops::value`'s case slot).
        _ if instruction.op().control_flow_layout()
            == quench_runtime::bytecode::ControlFlowLayout::BranchTable =>
        {
            branch_table(state, instruction)?;
            Flow::Stop(None)
        }
        _ if compare_jump => {
            compare_decided(cx, state, instruction)?;
            Flow::Stop(None)
        }
        _ => return apply_store(cx, site, state, rels, out),
    };
    Ok(Some(flow))
}

/// The stores of `site`: a literal's element definition, and an indexed store (the catalog's element-store column),
/// named or of an element.
fn apply_store(
    cx: &Context<'_>,
    site: Site<'_>,
    state: &mut [Val],
    rels: &LeTable,
    out: &mut Out,
) -> Result<Option<Flow>, String> {
    let Site {
        pc, instruction, ..
    } = site;
    if is_define_array_element_opcode(instruction) {
        crate::aot::residual::heap::define_element(state, instruction, &mut out.facts)?;
    } else if instruction.op().stores_element() {
        // A key the key rule names a property of is a named store (`heap::store_named_key`), any other an element's.
        if !crate::aot::residual::heap::store_named_key(cx, state, instruction, &mut out.facts)? {
            crate::aot::residual::heap::store_element(
                cx,
                (pc, state),
                rels,
                instruction,
                &mut out.facts,
            )?;
        }
    } else {
        return Ok(None);
    }
    Ok(Some(Flow::Stop(None)))
}

/// The branch table's selector: unset, or an int32.
fn branch_table(state: &[Val], instruction: WideInstruction) -> Result<(), String> {
    match register(state, instruction.register_a())? {
        Val::Unset => Ok(()),
        kind if kind.rank() == Some(RANK_INT32) => Ok(()),
        other => Err(format!("a branch table on {other:?}")),
    }
}

/// Checks a compare-jump's comparison unless the kinds decide it.
fn compare_decided(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Result<(), String> {
    let operator = instruction.binary_operator_field();
    let (left, right) = (
        operand(cx, state, instruction.operand_b())?,
        operand(cx, state, instruction.operand_c())?,
    );
    if crate::aot::residual::ops::decided(cx.facts, operator, &left, &right).is_none()
        && !crate::aot::residual::ops::tested_by_value(cx.facts, operator, &left, &right)
    {
        crate::aot::residual::ops::comparison(&cx.facts.run, operator, &left, &right)?;
    }
    Ok(())
}

/// The kind an instruction that produces a value writes to its result register: a call's, a construct's, a
/// closure's, a literal's or the operation's own.
fn produce_value(
    cx: &Context<'_>,
    site: Site<'_>,
    state: &mut [Val],
    rels: &LeTable,
    out: &mut Out,
) -> Result<Val, String> {
    let Site {
        pc,
        instruction,
        performed,
        ..
    } = site;
    match instruction.op() {
        _ if is_forwarding_call_opcode(instruction) => {
            crate::aot::residual::heap::called_out(cx, state, &mut out.facts);
            crate::aot::residual::ops::forwarding_call(cx, state, pc, instruction, out)
        }
        _ if is_call_opcode(instruction) => {
            crate::aot::residual::heap::called_out(cx, state, &mut out.facts);
            crate::aot::residual::stdin_lines::stepped(state, instruction);
            crate::aot::residual::ops::call(cx, state, pc, instruction, out)
        }
        _ if is_construct_opcode(instruction) => construct_value(cx, (pc, instruction), state, out),
        _ if let Some(function) = made_closure_function(instruction) => {
            Ok(closure_value(cx, function, out))
        }
        _ if crate::aot::residual::heap::object_literal(instruction).is_some() => {
            crate::aot::residual::heap::define_literal(cx, pc, state, instruction, &mut out.facts)
        }
        _ => operation_value(cx, (pc, performed), instruction, state, rels),
    }
}

/// A construct's value: the instance its constructor's callees make.
fn construct_value(
    cx: &Context<'_>,
    (pc, instruction): (usize, WideInstruction),
    state: &mut [Val],
    out: &mut Out,
) -> Result<Val, String> {
    crate::aot::residual::heap::called_out(cx, state, &mut out.facts);
    crate::aot::residual::heap::construct(
        cx,
        pc,
        state,
        instruction,
        (&mut out.calls, &mut out.facts),
    )
}

/// A closure of a function whose maker keeps a record holds the record's address (`Facts::bound`).
fn closure_value(cx: &Context<'_>, function: u32, out: &mut Out) -> Val {
    out.facts.parents[function as usize] = Some(cx.function);
    match cx.facts.records(cx.function) {
        true => Val::Bound(function),
        false => Val::Closure(function),
    }
}

/// The value of an operation the kinds decide: forwarded to the activation's `this` where the instruction names it.
fn operation_value(
    cx: &Context<'_>,
    at: (usize, Option<&Operation<u64, ()>>),
    instruction: WideInstruction,
    state: &mut [Val],
    rels: &LeTable,
) -> Result<Val, String> {
    let value = crate::aot::residual::ops::value(cx, at, instruction, state, rels)?;
    Ok(match crate::aot::residual::heap::this_atom(instruction) {
        Some(atom) => crate::aot::residual::heap::forwarded(cx, state, atom, value),
        None => value,
    })
}
