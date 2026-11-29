//! The value each residual instruction defines (`kinds::transfer`), and the numeric operators'
//! kinds, which the lowering emits by the same rules (`lower`).
use super::kinds::{constant, operand, register, Context, Piece, Val, RANK_INT32};
use oxc_ast::ast::{BinaryOperator as B, UnaryOperator as U};
use quench_runtime::bytecode::{Op, Operand, OperandKind, WideInstruction};
use quench_runtime::cranelift_codegen::ir::condcodes::{FloatCC, IntCC};

/// The bits of a shift count an int32 shift reads: the count is taken modulo 32.
const SHIFT_COUNT_MASK: i64 = 31;
/// The operators an int32 computes bitwise.
const BITWISE: &[B] = &[B::ShiftLeft, B::ShiftRight, B::BitwiseOR, B::BitwiseXOR, B::BitwiseAnd];
/// The operators an int53 computes: a sum or difference of int32s.
const INTEGER: &[B] = &[B::Addition, B::Subtraction];
/// The operators a binary64 computes.
const FLOAT: &[B] = &[B::Addition, B::Subtraction, B::Multiplication, B::Division];

/// How a numeric binary operator computes: on int32s (bitwise), on int53s (a sum or
/// difference of int32s), or on binary64s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Arith {
    Bitwise(u32),
    /// `>>>` by a constant count of 1 to 31, whose result is an int32.
    UnsignedShiftNarrow,
    /// `>>>` by any other count: an unsigned 32-bit result.
    UnsignedShift,
    Integer(u32),
    Float(u32),
}

/// Whether the operator code `operator` is one of `operators`.
fn is_one_of(operator: u32, operators: &[B]) -> bool {
    operators.iter().any(|op| *op as u32 == operator)
}

/// The arithmetic of `operator` over numeric kinds of rank `left` and `right`, with the right
/// operand's constant count where it has one; `None` for an operator residual images do not keep.
pub(super) fn arith(operator: u32, left: u8, right: u8, count: Option<f64>) -> Option<Arith> {
    Some(match () {
        _ if is_one_of(operator, BITWISE) => Arith::Bitwise(operator),
        _ if operator == B::ShiftRightZeroFill as u32 => unsigned_shift(count),
        _ if is_one_of(operator, INTEGER) && left == RANK_INT32 && right == RANK_INT32 => Arith::Integer(operator),
        _ if is_one_of(operator, FLOAT) => Arith::Float(operator),
        _ => return None,
    })
}

/// The arithmetic of `>>>`: a constant count that is a whole number of 1 to 31 keeps an int32.
fn unsigned_shift(count: Option<f64>) -> Arith {
    match count {
        Some(count) if (count as i64 & SHIFT_COUNT_MASK) != 0 && count == count.trunc() => Arith::UnsignedShiftNarrow,
        _ => Arith::UnsignedShift,
    }
}

/// The kind an arithmetic leaves.
pub(super) fn arith_kind(arith: Arith) -> Val {
    match arith {
        Arith::Bitwise(_) | Arith::UnsignedShiftNarrow => Val::Int32,
        Arith::Integer(_) => Val::Int53,
        Arith::UnsignedShift | Arith::Float(_) => Val::Number,
    }
}

/// The comparison codes a residual jump keeps: the relations and the equalities, which on
/// Numbers agree whether strict or loose.
pub(super) fn comparison(operator: u32, left: &Val, right: &Val) -> Result<u8, String> {
    if *left == Val::Unset || *right == Val::Unset {
        return Ok(0);
    }
    if left.is_pointer() || right.is_pointer() {
        return super::heap::pointer_comparison(operator, left, right);
    }
    let rank = left.rank().zip(right.rank()).map(|(a, b)| a.max(b)).ok_or("a comparison of non-numbers")?;
    let known = [B::LessThan, B::LessEqualThan, B::GreaterThan, B::GreaterEqualThan, B::StrictEquality,
        B::StrictInequality, B::Equality, B::Inequality];
    known.iter().any(|op| *op as u32 == operator).then_some(rank).ok_or_else(|| format!("comparison operator {operator}"))
}

/// The constant number `operand` names, if it is one.
pub(super) fn constant_number(cx: &Context<'_>, operand: Operand) -> Option<f64> {
    match (operand.kind(), cx.program.constants.get(usize::from(operand.payload()))) {
        (Some(OperandKind::Constant), Some(quench_runtime::bytecode::Constant::Number(number))) => Some(*number),
        _ => None,
    }
}

/// The value `instruction` at `pc` defines in its result register.
pub(super) fn value(cx: &Context<'_>, pc: usize, instruction: WideInstruction, state: &[Val]) -> Result<Val, String> {
    Ok(match instruction.op() {
        Op::LoadConst => constant(cx.program, instruction.constant_index()),
        Op::Move => register(state, instruction.register_b())?,
        Op::LoadEnvLocal => env_local(cx, state, instruction)?,
        Op::Unary => unary(instruction.unary_operator(), register(state, instruction.register_b())?)?,
        Op::IncDec => inc_dec(state, instruction)?,
        Op::Binary => binary(cx, pc, instruction, state)?,
        Op::LoadThis => cx.this.clone(),
        Op::MakeArray => Val::Array(cx.function, pc as u32),
        _ => host_value(cx, state, instruction)?,
    })
}

/// The value of an environment local, which the frame holds past its registers.
fn env_local(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> Result<Val, String> {
    state.get(cx.registers + instruction.local_slot()).cloned().ok_or_else(|| "an environment local past the frame".into())
}

/// The value of a read of the host: a global name, a field of a host object, or an element of
/// `process.argv`.
fn host_value(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> Result<Val, String> {
    match instruction.op() {
        Op::LoadName => load_name(cx, instruction),
        Op::GetField => field(cx, instruction, state),
        Op::LoadCapture => super::heap::capture(cx, instruction),
        Op::GetIndex => element(cx, state, instruction),
        op => Err(format!("the instruction {op:?}")),
    }
}

/// The host object a global name reads.
fn load_name(cx: &Context<'_>, instruction: WideInstruction) -> Result<Val, String> {
    match cx.program.atoms.get(instruction.atom_index() as usize) {
        Some("process") => Ok(Val::Process),
        Some("console") => Ok(Val::Console),
        name => Err(format!("the global {name:?}")),
    }
}

/// The host object or number a field read names.
fn field(cx: &Context<'_>, instruction: WideInstruction, state: &[Val]) -> Result<Val, String> {
    let Some(quench_runtime::bytecode::FieldLookup::Atom { atom, base, .. }) = instruction.field_lookup() else {
        return Err("a field read by site".into());
    };
    let base = match base.register_index() {
        Some(register) => super::kinds::register(state, register)?,
        None if base == quench_runtime::bytecode::FieldBase::THIS => cx.this.clone(),
        None => return Err("a field of no register".into()),
    };
    if base.is_pointer() {
        return super::heap::load_field(cx, &base, atom);
    }
    Ok(match (base, cx.program.atoms.get(atom as usize)) {
        (Val::Closure(class), Some("prototype")) => Val::Prototype(class),
        // A base no round has solved yet (an element before its definitions are joined).
        (Val::Unset, _) => Val::Unset,
        (Val::Process, Some("argv")) => Val::Argv,
        (Val::Argv, Some("length")) => Val::Int32,
        (Val::Console, Some("log")) => Val::Log,
        (base, name) => return Err(format!("the field {name:?} of {base:?}")),
    })
}

/// The element of `process.argv` a numeric index reads.
fn element(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> Result<Val, String> {
    match (operand(cx, state, instruction.operand_b())?, operand(cx, state, instruction.operand_c())?) {
        (Val::Argv, index) if index.rank().is_some() => Ok(Val::Argument),
        (Val::Array(function, pc), Val::Int32) => {
            let index = static_index(cx, instruction.operand_c()).ok_or("an element at an index the build does not know")?;
            Ok(cx.facts.element((function, pc), index).cloned().unwrap_or(Val::Unset))
        }
        (Val::Array(..), Val::Unset) => Ok(Val::Unset),
        (base, _) => Err(format!("an element of {base:?}")),
    }
}

/// The index a register operand holds where the build fixes it: the register's only writer in
/// the function is a constant load of a whole number (its kind, an int32 where it is read, rules
/// out the paths that skip the load), so an element read at it needs no bounds test.
pub(super) fn static_index(cx: &Context<'_>, operand: Operand) -> Option<usize> {
    let register = operand.register_index()?;
    let mut writers = cx.program.function(cx.function as usize).instructions().filter(|instruction| instruction.written_registers().any(|written| written == register));
    let (writer, None) = (writers.next()?, writers.next()) else { return None };
    match (writer.op(), cx.program.constants.get(writer.constant_index())) {
        (Op::LoadConst, Some(quench_runtime::bytecode::Constant::Number(number))) if *number >= 0.0 && *number == number.trunc() => Some(*number as usize),
        _ => None,
    }
}

/// The kind of an update: `++` or `--` of a numeric register keeps an int53 or a Number.
/// `state` on the branch of a comparison jump where its comparison holds (`taken` false): an
/// int32 found below another int32 (`i < n`, `n > i`) is `Bounded` there.
pub(super) fn bounded(cx: &Context<'_>, state: &[Val], instruction: WideInstruction, taken: bool) -> Vec<Val> {
    let mut state = state.to_vec();
    if instruction.op() != Op::JumpBinaryFalse || taken {
        return state;
    }
    let operator = instruction.binary_operator_field();
    let (low, high) = match operator {
        op if op == B::LessThan as u32 => (instruction.operand_b(), instruction.operand_c()),
        op if op == B::GreaterThan as u32 => (instruction.operand_c(), instruction.operand_b()),
        _ => return state,
    };
    let int32 = |side| operand(cx, &state, side).ok().and_then(|kind| kind.rank()) == Some(RANK_INT32);
    if let (Some(register), true, true) = (low.register_index(), int32(low), int32(high)) {
        state[usize::from(register)] = Val::Bounded;
    }
    state
}

pub(super) fn inc_dec(state: &[Val], instruction: WideInstruction) -> Result<Val, String> {
    Ok(match register(state, instruction.register_b())? {
        Val::Bounded if instruction.boolean_flag() == Some(false) => Val::Int32,
        Val::Int32 | Val::Int53 | Val::Bounded if instruction.boolean_flag().is_some() => Val::Int53,
        Val::Number if instruction.boolean_flag().is_some() => Val::Number,
        Val::Unset => Val::Unset,
        other => return Err(format!("an update of {other:?}")),
    })
}

fn unary(operator: u32, operand: Val) -> Result<Val, String> {
    match (operand, operator) {
        (Val::Unset, _) => Ok(Val::Unset),
        (Val::Argument, op) if op == U::UnaryPlus as u32 => Ok(Val::Number),
        (value, op) if op == U::UnaryPlus as u32 && value.rank().is_some() => Ok(value),
        (value, op) if op == U::UnaryNegation as u32 && value.rank().is_some() => Ok(Val::Number),
        (value, op) => Err(format!("unary operator {op} of {value:?}")),
    }
}

/// A binary operator's value: numeric arithmetic, or a string built by `+`.
fn binary(cx: &Context<'_>, pc: usize, instruction: WideInstruction, state: &[Val]) -> Result<Val, String> {
    let (left, right) = (operand(cx, state, instruction.operand_b())?, operand(cx, state, instruction.operand_c())?);
    let operator = instruction.binary_operator();
    // A value no round has solved yet (a call before its callee's return is known).
    if left == Val::Unset || right == Val::Unset {
        return Ok(Val::Unset);
    }
    if let (Some(a), Some(b)) = (left.rank(), right.rank()) {
        if comparison(operator, &left, &right).is_ok() {
            return Ok(Val::Boolean);
        }
        let arith = arith(operator, a, b, constant_number(cx, instruction.operand_c())).ok_or_else(|| format!("binary operator {operator}"))?;
        return Ok(arith_kind(arith));
    }
    if operator != B::Addition as u32 {
        return Err(format!("binary operator {operator} of {left:?} and {right:?}"));
    }
    let mut pieces = pieces_of(pc, 0, left)?;
    pieces.extend(pieces_of(pc, 1, right)?);
    Ok(Val::Concat(pieces.into()))
}

/// The parts `value`, the `+` at `pc`'s operand `side` (0 left, 1 right), adds to its string.
fn pieces_of(pc: usize, side: u8, value: Val) -> Result<Vec<Piece>, String> {
    Ok(match value {
        Val::Text(text) => vec![Piece::Text(text)],
        Val::Concat(pieces) => pieces.to_vec(),
        Val::Undefined => vec![Piece::Text("undefined".into())],
        Val::Int32 | Val::Bounded | Val::Int53 | Val::Argument => vec![Piece::Value { pc: pc as u32, side, kind: value }],
        other => return Err(format!("a string of {other:?}")),
    })
}

/// The value a call defines: `console.log`'s `undefined`, or what a known closure returns.
pub(super) fn call(cx: &Context<'_>, state: &[Val], instruction: WideInstruction, calls: &mut Vec<super::kinds::Call>) -> Result<Val, String> {
    if instruction.direct_eval() {
        return Err("a direct eval".into());
    }
    let window = instruction.call_window();
    let arguments = (0..window.count).map(|at| register(state, window.base + at)).collect::<Result<Vec<_>, _>>()?;
    match register(state, instruction.register_b())? {
        Val::Log => {
            for argument in &arguments {
                printable(argument)?;
            }
            Ok(Val::Undefined)
        }
        Val::Closure(function) => {
            // Its `this`: the receiver register (`undefined` for a plain call), as the engine reads it.
            let this = if reads_this(cx, function) { register(state, instruction.register_c())? } else { Val::Undefined };
            calls.push((function, arguments, this));
            Ok(cx.functions.get(function as usize).and_then(Option::as_ref).map_or(Val::Unset, |known| known.returns.clone()))
        }
        Val::Unset => Ok(Val::Unset),
        callee => Err(format!("a call of {callee:?}")),
    }
}

/// Whether `function` reads its `this` (a `this` load, field read or field store).
fn reads_this(cx: &Context<'_>, function: u32) -> bool {
    cx.program.function(function as usize).instructions().any(|instruction| match instruction.op() {
        Op::LoadThis | Op::SetThisField => true,
        Op::GetField => matches!(instruction.field_lookup(), Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) if base == quench_runtime::bytecode::FieldBase::THIS),
        _ => false,
    })
}

/// Whether `console.log` writes `value` as a residual line keeps it.
pub(super) fn printable(value: &Val) -> Result<(), String> {
    match value {
        Val::Text(_) | Val::Concat(_) | Val::Int32 | Val::Bounded | Val::Int53 | Val::Argument | Val::Undefined | Val::Unset => Ok(()),
        other => Err(format!("console.log of {other:?}")),
    }
}

/// Whether the operator code `operator` is `op`.
pub(super) fn is_op(operator: u32, op: B) -> bool {
    operator == op as u32
}

/// The float condition code a comparison jump branches on for `operator`.
pub(super) fn float_condition(operator: u32) -> FloatCC {
    match () {
        _ if is_op(operator, B::LessThan) => FloatCC::LessThan,
        _ if is_op(operator, B::LessEqualThan) => FloatCC::LessThanOrEqual,
        _ if is_op(operator, B::GreaterThan) => FloatCC::GreaterThan,
        _ if is_op(operator, B::GreaterEqualThan) => FloatCC::GreaterThanOrEqual,
        _ if is_op(operator, B::StrictEquality) || is_op(operator, B::Equality) => FloatCC::Equal,
        _ => FloatCC::NotEqual,
    }
}

/// The integer condition code a comparison jump branches on for `operator`.
pub(super) fn int_condition(operator: u32) -> IntCC {
    match () {
        _ if is_op(operator, B::LessThan) => IntCC::SignedLessThan,
        _ if is_op(operator, B::LessEqualThan) => IntCC::SignedLessThanOrEqual,
        _ if is_op(operator, B::GreaterThan) => IntCC::SignedGreaterThan,
        _ if is_op(operator, B::GreaterEqualThan) => IntCC::SignedGreaterThanOrEqual,
        _ if is_op(operator, B::StrictEquality) || is_op(operator, B::Equality) => IntCC::Equal,
        _ => IntCC::NotEqual,
    }
}
