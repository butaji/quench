//! The value each residual instruction defines (`kinds::transfer`), and the numeric operators'
//! kinds, which the lowering emits by the same rules (`lower`).
use super::builtins;
use super::heap::Facts;
use super::integral;
use super::kinds::{
    Bound, Context, Cut, Intrinsic, Piece, RANK_INT32, RANK_NUMBER, Val, constant, operand,
    register,
};
use super::reals;
use super::trails::{self, LeTable};
use oxc_ast::ast::{BinaryOperator as B, UnaryOperator as U};
use quench_layers::engine::closed::Absence;
use quench_runtime::bytecode::{ImmediateRole, Operand, OperandKind, Traits, WideInstruction};
use quench_runtime::staged::meaning::performed;
use quench_runtime::staged::meaning_facts::{
    argument_index, async_iterable_register, copied_register, element_read_operands,
    for_in_started_register, loaded_constant_index, read_field_lookup,
};
use quench_runtime::staged::meaning_facts::is_binary_instruction;
use quench_runtime::staged::meaning_residual::{
    is_arguments_length_opcode, is_get_index_opcode, is_inc_dec_opcode, is_load_this_opcode,
    is_unary_opcode,
};
use quench_runtime::staged::{
    Allocation, Domain, NegativeZero, NumberOperation, Operation, Overflow, numeric,
};
use quench_runtime::tier_surface::Native;
use quench_runtime::typed_ir::IntRange;
use quench_runtime::vm::native_rows::math_function_rows;
use quench_runtime::vm::operations::NumberArithmetic;
use std::borrow::Cow;
use std::sync::LazyLock;

#[path = "ops/arguments.rs"]
mod arguments;
pub(super) use arguments::forwarding_call;
use arguments::{argument_get, arguments_length};
#[path = "ops/arith.rs"]
mod arith;
#[path = "ops/calls.rs"]
mod calls;
#[path = "ops/ranges.rs"]
mod ranges;
pub(super) use arith::*;
pub(super) use calls::call;
pub(super) use ranges::*;
#[path = "ops/compare.rs"]
mod compare;
pub(super) use compare::*;
#[path = "ops/intrinsics.rs"]
mod intrinsics;
pub(super) use intrinsics::*;
#[path = "ops/access.rs"]
mod access;
pub(super) use access::*;
#[path = "ops/fields.rs"]
mod fields;
pub(super) use fields::*;
#[path = "ops/keys.rs"]
mod keys;
pub(super) use keys::{Keyed, keyed};
#[path = "ops/narrow.rs"]
mod narrow;
pub(super) use narrow::*;
#[path = "ops/arguments.rs"]
mod arguments;
pub(super) use arguments::forwarding_call;
use arguments::*;
#[path = "ops/operators.rs"]
mod operators;
#[path = "ops/rows.rs"]
pub(super) mod rows;
pub(super) use operators::*;

/// The value `instruction` at `pc` defines in its result register.
pub(super) fn value(
    cx: &Context<'_>,
    (pc, performed): (usize, Option<&Operation<u64, ()>>),
    instruction: WideInstruction,
    state: &[Val],
    rels: &LeTable,
) -> Result<Val, String> {
    // A read of a local slot, a frame's or its environment's (the catalog's slot-load columns).
    if instruction.op().traits().has(Traits::FRAME_LOCAL_LOAD)
        || instruction.op().traits().has(Traits::ENV_LOCAL_LOAD)
    {
        return local(cx, state, instruction);
    }
    if let Some(value) = to_numeric_value(state, performed) {
        return value;
    }
    if let Some(value) = switch_value(cx, state, instruction) {
        return value;
    }
    if let Some(value) = allocation_value(cx, state, pc, instruction) {
        return value;
    }
    operation_value(cx, pc, instruction, state, rels)
}

/// ToNumeric of a number (a postfix update's old value) is the number, its kind kept.
fn to_numeric_value(
    state: &[Val],
    performed: Option<&Operation<u64, ()>>,
) -> Option<Result<Val, String>> {
    let source = quench_runtime::staged::meaning_facts::to_numeric_source(performed)?;
    Some(register(state, source).and_then(|kind| match kind {
        kind if kind.rank().is_some() => Ok(kind),
        // A Number-or-`undefined` with no `null` is held as its binary64, `undefined` as NaN: ToNumeric of it is
        // that Number, the same word.
        Val::NumberOptional(false) => Ok(Val::Number),
        Val::Unset => Ok(Val::Unset),
        other => Err(format!("ToNumeric of {other:?}")),
    }))
}

/// The case slot of a dense `switch` (`IntCaseIndex`): an int32 discriminant's slot among the labels, or the no-match
/// slot past them.
fn switch_value(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Option<Result<Val, String>> {
    let Some(NumberOperation::IntCase(numeric::IntCaseOperation { source, count, .. })) =
        quench_runtime::staged::Operation::<u64, ()>::number_of(instruction)
    else {
        return None;
    };
    Some(operand(cx, state, source).and_then(|kind| match kind {
        Val::Unset => Ok(Val::Unset),
        kind if kind.rank() == Some(RANK_INT32) => Ok(Val::Int(
            IntRange::bounds(0, i64::from(count)).unwrap_or(IntRange::FULL),
        )),
        other => Err(format!("a switch on {other:?}")),
    }))
}

/// An array literal is its site's words; an empty object literal or table an object of its site's class (`Bodies::literals`);
/// a regular expression literal and a concatenation of a window of parts are their own kinds.
fn allocation_value(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
) -> Option<Result<Val, String>> {
    let (_, allocation) = Allocation::decode(instruction, &[])?;
    Some(match allocation {
        allocation if super::bodies::empty_object(allocation) => cx
            .bodies
            .literal_class(cx.function, pc)
            .map(Val::Object)
            .ok_or_else(|| "an object literal at no site".into()),
        Allocation::Array {
            one_based: true, ..
        } => Err("a Lua table of positional fields, whose slots count from 1".into()),
        Allocation::Array { .. } | Allocation::ConstArray { .. } => {
            Ok(Val::Array(cx.function, pc as u32))
        }
        Allocation::RegExp { site, .. } => super::regexp::literal((cx.program, cx.facts), site),
        Allocation::Concat { window } => concatenation_value(state, pc, window),
        _ => return None,
    })
}

/// A concatenation of a window of parts (`a + b + c` of strings): its pieces, each part's own (`pieces_of`).
fn concatenation_value(
    state: &[Val],
    pc: usize,
    window: quench_runtime::bytecode::RegisterWindow,
) -> Result<Val, String> {
    let parts = (0..window.count)
        .map(|at| register(state, window.base + at))
        .collect::<Result<Vec<_>, _>>()?;
    if parts.contains(&Val::Unset) {
        return Ok(Val::Unset);
    }
    let mut pieces = Vec::new();
    for (side, part) in parts.into_iter().enumerate() {
        let side = u8::try_from(side).map_err(|_| "a concatenation of too many parts")?;
        pieces.extend(pieces_of(pc, side, part)?);
    }
    Ok(Val::Concat(pieces.into()))
}

/// The value of an operation the kinds decide by its row: a constant, a move, an operator's, or an environment's read.
fn operation_value(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    state: &[Val],
    rels: &LeTable,
) -> Result<Val, String> {
    Ok(match instruction.op() {
        _ if let Some(index) = loaded_constant_index(instruction) => constant(cx.program, index),
        _ if let Some(source) = copied_register(performed(instruction).as_ref()) => {
            register(state, source)?
        }
        _ if is_unary_opcode(instruction) => unary(
            instruction.unary_operator(),
            register(state, instruction.register_b())?,
        )?,
        _ if is_inc_dec_opcode(instruction) => inc_dec(&cx.facts.run, state, instruction)?,
        // The specialized numeric rows (`NumericAdd`, `NumericMultiply`) are `Binary` of their operator.
        _ if is_binary_instruction(instruction)
            || quench_runtime::staged::meaning::is_numeric_add(instruction)
            || quench_runtime::staged::meaning::is_numeric_multiply(instruction) =>
        {
            binary(cx, pc, instruction, state)?
        }
        _ => environment_value(cx, pc, instruction, state, rels)?,
    })
}

/// The value of `this`, the argument count and the arguments, or a host's value.
fn environment_value(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    state: &[Val],
    rels: &LeTable,
) -> Result<Val, String> {
    Ok(match instruction.op() {
        _ if is_load_this_opcode(instruction) => *cx.this,
        _ if is_arguments_length_opcode(instruction) => arguments_length(cx)?,
        _ if let Some(index) = argument_index(performed(instruction).as_ref()) => {
            argument_get(cx, state, index)?
        }
        _ => host_value(cx, pc, state, rels, instruction)?,
    })
}

/// An element of a union of growing arrays: the join of their values, or `undefined`, at an int32 or Number key (its
/// records' length words test it, as `Emitter::unbounded_element_plan`); a Number that may be absent is held as its
/// NaN, which names no element, as `undefined` and `null` name none. No bound a comparison proved for one member
/// holds for the others, so no key is taken as bounded.
fn union_element(cx: &Context<'_>, sites: &[(u32, u32)], key: Val) -> Result<Val, String> {
    match key {
        Val::Unset => Ok(Val::Unset),
        Val::Int(_) | Val::Number | Val::Real(..) | Val::Integer(_) | Val::NumberOptional(_) => {
            let values = super::union::union_values(cx.facts, sites)?;
            Ok(values.join(&Val::Undefined, &cx.facts.run.lattice))
        }
        other => Err(format!("an element of a union of arrays at {other:?}")),
    }
}

/// The value of a local, which the frame holds past its registers.
fn local(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> Result<Val, String> {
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

/// The value of a read of the host: a global name, a field of a host object, or an element of
/// `process.argv`.
fn host_value(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    rels: &LeTable,
    instruction: WideInstruction,
) -> Result<Val, String> {
    match instruction.op() {
        _ if instruction.op().loads_name() => load_name(cx, instruction),
        _ if let Some(lookup) = read_field_lookup(performed(instruction).as_ref()) => {
            field(cx, pc, lookup, state).map(|value| held(cx, pc, lookup, value))
        }
        _ if is_get_index_opcode(instruction) => element(cx, pc, state, rels, instruction),
        _ if let Some(object) = for_in_started_register(performed(instruction).as_ref()) => {
            super::enumerate::request(cx, pc, state, object)
        }
        _ if let Some(source) = async_iterable_register(performed(instruction).as_ref()) => {
            super::stdin_lines::async_iterator(&register(state, source)?)
        }
        op => Err(format!("the instruction {op:?}")),
    }
}

/// A field read's `value`, a `Length` holding to the frame slot its base came from (`holder`).
fn held(
    cx: &Context<'_>,
    pc: usize,
    lookup: quench_runtime::bytecode::FieldLookup,
    value: Val,
) -> Val {
    let base = match lookup {
        quench_runtime::bytecode::FieldLookup::Atom { base, .. } => base.register_index(),
        _ => None,
    };
    match (value, base) {
        (Val::Length(bound), Some(base)) => Val::Length(super::kinds::Bound {
            holder: holder(cx, pc, base),
            ..bound
        }),
        (value, _) => value,
    }
}

/// The frame slot that holds the value `register` holds at `pc`: the home it was loaded from (`loaded_local`: a
/// local, a capture's, a field of `this`), else the register of the first read of its access path in its run
/// (`paths::first_read`), else the register itself. Every write of a slot ends its bounds (`kinds::unbind`).
pub(super) fn holder(cx: &Context<'_>, pc: usize, register: u16) -> u16 {
    let slot = loaded_local(cx, pc, register)
        .or_else(|| super::paths::first_read(cx, pc, register).map(usize::from))
        .unwrap_or_else(|| usize::from(register));
    let held = u16::try_from(slot)
        .ok()
        .filter(|slot| *slot != super::kinds::UNHELD)
        .unwrap_or(super::kinds::UNHELD);
    cx.facts.run.note_holder(held);
    held
}

/// Whether `instruction` is an operation the image leaves to the engine where the run has an exact fallback: it
/// restarts as the engine's run there (`Emitter::trap`), so nothing runs past it. An indexed read of a run-time
/// string, or of an object of classes (whose elements are fields no class lays out, or a `null` base's TypeError); a
/// throw of a value other than an error record, which no handler of the image catches as one; a read of a field some
/// classes of a union hold as a method and some as a field (`union::load_field`).
pub(super) fn traps(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> bool {
    // A trap needs the run's exact fallback (`heap::Run::assume`): without one, nothing traps, whatever the operands.
    if !cx.facts.run.fallback() {
        return false;
    }
    let element = element_read_operands(performed(instruction).as_ref()).is_some_and(|(base, _)| {
        operand(cx, state, base).is_ok_and(|base| {
            matches!(
                base,
                Val::Str | Val::Object(_) | Val::Ref(_) | Val::Union(..) | Val::Nullish(Some(_))
            )
        })
    });
    let thrown = || {
        quench_runtime::staged::Operation::is_throw(instruction)
            && !matches!(
                state.get(usize::from(instruction.register_a())),
                Some(Val::Failure | Val::Unset) | None
            )
    };
    (element
        || thrown()
        || mixed_union_read(cx, state, instruction)
        || primitive_store(cx, state, instruction))
        && cx.facts.run.assume()
}

/// Whether `instruction` reads a field of a union whose classes disagree on it (`union::load_field` declines).
fn mixed_union_read(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> bool {
    let Some(quench_runtime::bytecode::FieldLookup::Atom { atom, base, .. }) =
        read_field_lookup(performed(instruction).as_ref())
    else {
        return false;
    };
    let classes = match base
        .register_index()
        .and_then(|at| state.get(usize::from(at)))
    {
        Some(Val::Union(classes, _)) => classes.get(),
        _ => return false,
    };
    let name = cx.program.atoms.get(atom as usize);
    super::union::load_field(cx.facts, &classes, atom, name).is_err()
}

/// Whether `instruction` stores a field of a dynamic word that holds no object: a primitive's, which no later read
/// sees, or `null`'s TypeError.
fn primitive_store(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> bool {
    instruction.op().traits().has(Traits::OWN_FIELD_WRITE)
        && super::heap::store_target(cx, state, instruction)
            .is_ok_and(|target| target.primitive_word())
}

/// Whether `instruction` reads a field of a value the solve holds `null` or `undefined` (`heap::load_field`'s nullish
/// arm, whose read of word 0 faults): it raises its TypeError there, and nothing runs past it.
pub(super) fn faults(state: &[Val], instruction: WideInstruction) -> bool {
    let Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) =
        read_field_lookup(performed(instruction).as_ref())
    else {
        return false;
    };
    base.register_index()
        .and_then(|register| state.get(usize::from(register)))
        .is_some_and(|base| matches!(base, Val::Null | Val::Undefined))
}

/// Whether `function` reads its `this`: the engine's one fact of it (`bytecode::activation_reads_this`).
pub(super) fn reads_this(cx: &Context<'_>, function: u32) -> bool {
    quench_runtime::bytecode::activation_reads_this(
        cx.program,
        cx.program.function(cx.bodies.origin(function)),
    )
}
