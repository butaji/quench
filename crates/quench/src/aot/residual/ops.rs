//! The value each residual instruction defines (`kinds::transfer`), and the numeric operators'
//! kinds, which the lowering emits by the same rules (`lower`).
use super::kinds::{constant, operand, register, Context, Piece, Val, INT32_BITS, RANK_INT32};
use oxc_ast::ast::{BinaryOperator as B, UnaryOperator as U};
use quench_runtime::bytecode::{Op, Operand, OperandKind, WideInstruction};
use quench_runtime::staged::{numeric, Domain, NegativeZero, NumberOperation, Overflow};
use quench_runtime::vm::operations::{NumberArithmetic, NumberBitwise};
use quench_runtime::cranelift_codegen::ir::condcodes::IntCC;

/// The most magnitude bits an integer kind keeps: every integer up to 2^53 is a binary64, so a
/// truncated integer operation whose exact result stays within it computes as the wrapping int32 one.
pub(super) const EXACT_BITS: u8 = 53;

/// The staged Number operation a numeric `Binary` is (`staged::numeric::binary_operation`, the one
/// decode every tier takes), with the domain and overflow its operands' kinds decide, and the kind it
/// defines. `truncated`: every use of its value applies ToInt32 (`aot_facts::truncated`). `None` for
/// an operation whose row would leave on these facts (a remainder, a zero-fill shift by a count that
/// may be zero), which residual images do not keep.
pub(super) fn number(instruction: WideInstruction, kinds: (&Val, &Val), constants: [Option<f64>; 2], truncated: bool) -> Option<(NumberOperation, Val)> {
    kinds.0.rank().zip(kinds.1.rank())?;
    let decoded = numeric::binary_operation(instruction.binary_operator(), instruction.result_register(), instruction.operand_b(), instruction.operand_c())?;
    match decoded {
        NumberOperation::Arithmetic { destination, left, right, operation, .. } => {
            let integral = |domain, overflow, zero| NumberOperation::Arithmetic { destination, left, right, operation, domain, overflow, zero };
            // A product of an int32 and a positive constant is never -0; a truncated one's sign is never read.
            let zero = if truncated || constants.iter().flatten().all(|constant| *constant > 0.0) { NegativeZero::Ignore } else { NegativeZero::Exit };
            Some(match integer_bits(operation, kinds, constants) {
                Some(bits) if bits < INT32_BITS => (integral(Domain::Int32, Overflow::Impossible, zero), Val::Exact(bits)),
                Some(bits) if truncated => (integral(Domain::Int32, Overflow::Wrap, NegativeZero::Ignore), Val::Wrapped(bits)),
                _ => (decoded, Val::Number),
            })
        }
        NumberOperation::Bitwise { operation, .. } => bitwise(operation, constants).map(|kind| (decoded, kind)),
        _ => None,
    }
}

/// The magnitude bits of an integer `+`, `-` or `*` of two kinds (`Val::magnitude`, a constant's own),
/// where they stay within `EXACT_BITS`. A product needs a constant side, so it stays linear.
fn integer_bits(operation: NumberArithmetic, (left, right): (&Val, &Val), constants: [Option<f64>; 2]) -> Option<u8> {
    let (a, b) = (magnitude(left, constants[0])?, magnitude(right, constants[1])?);
    let bits = match operation {
        NumberArithmetic::Add | NumberArithmetic::Subtract => a.max(b) + 1,
        NumberArithmetic::Multiply if constants.iter().any(Option::is_some) => a + b,
        _ => return None,
    };
    (bits <= EXACT_BITS).then_some(bits)
}

/// The magnitude bits of an operand: its constant's (|c| <= 2^bits) where it is a whole one, else its kind's.
fn magnitude(kind: &Val, constant: Option<f64>) -> Option<u8> {
    match constant {
        Some(constant) if constant == constant.trunc() && constant.abs() <= f64::from(u32::MAX) => Some(constant.abs().log2().ceil().max(0.0) as u8),
        Some(_) => None,
        None => kind.magnitude(),
    }
}

/// The kind a bitwise operation defines: an int32 in `0..=k` for a mask by a constant `k` of
/// `0..=i32::MAX` on either side (`x & k`), else an int32. A zero-fill shift is an int32 only by
/// a constant count of 1 to 31, where the row's test of a zero count folds away (`None` otherwise).
fn bitwise(operation: NumberBitwise, constants: [Option<f64>; 2]) -> Option<Val> {
    let whole = |constant: &f64| *constant == constant.trunc();
    Some(match operation {
        NumberBitwise::And => match constants[1].or(constants[0]) {
            Some(mask) if whole(&mask) && (0.0..=f64::from(i32::MAX)).contains(&mask) => Val::Masked(mask as u32),
            _ => Val::Int32,
        },
        NumberBitwise::ShiftRightUnsigned => match constants[1] {
            Some(count) if whole(&count) && (1.0..f64::from(u32::BITS)).contains(&count) => Val::Int32,
            _ => return None,
        },
        _ => Val::Int32,
    })
}

/// The rank a comparison of two runtime texts branches at: not a numeric width, the edge row.
pub(super) const RANK_TEXT: u8 = 3;

/// Whether `value` is a text the image holds at run time or the build knows.
fn is_text(value: &Val) -> bool {
    matches!(value, Val::Text(_) | Val::Line | Val::Argument)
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
    let known = [B::LessThan, B::LessEqualThan, B::GreaterThan, B::GreaterEqualThan, B::StrictEquality,
        B::StrictInequality, B::Equality, B::Inequality];
    if is_text(left) && is_text(right) {
        let equality = [B::StrictEquality, B::StrictInequality, B::Equality, B::Inequality];
        return equality.iter().any(|op| *op as u32 == operator)
            .then_some(RANK_TEXT).ok_or_else(|| format!("comparison operator {operator} of texts"));
    }
    let rank = left.rank().zip(right.rank()).map(|(a, b)| a.max(b)).ok_or("a comparison of non-numbers")?;
    known.iter().any(|op| *op as u32 == operator).then_some(rank).ok_or_else(|| format!("comparison operator {operator}"))
}

/// The value `await` yields for `value`: itself for a value that cannot be a thenable. No job is
/// pending before a residual program's await (its supported operations create none, and a host
/// call is a synchronous edge), so the await's own resume is the only job and the value it
/// settles with is the value it was given.
fn await_value(value: Val) -> Result<Val, String> {
    match value {
        Val::Undefined | Val::Null | Val::Int32 | Val::Bounded | Val::Wrapped(_) | Val::Number | Val::Text(_)
        | Val::Boolean | Val::Closure(_) | Val::Process | Val::Console | Val::Log | Val::Argv | Val::Argument | Val::Line => Ok(value),
        other => Err(format!("await of {other:?}, which may be a thenable")),
    }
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
        Op::Await => await_value(register(state, instruction.register_b())?)?,
        Op::LoadEnvLocal => env_local(cx, state, instruction)?,
        Op::Unary => unary(instruction.unary_operator(), register(state, instruction.register_b())?)?,
        Op::IncDec => inc_dec(state, instruction)?,
        Op::Binary => binary(cx, pc, instruction, state)?,
        Op::LoadThis => cx.this.clone(),
        Op::MakeArray => Val::Array(cx.function, pc as u32),
        // A literal site: the object site a `MakeObjectLiteral`/`MakeObject2` builds whole, or the
        // plain object `MakeObject` leaves for the field stores that follow it (`heap::store_field`).
        Op::MakeObject => Val::Literal(pc as u32),
        Op::MakeObjectLiteral | Op::MakeObject2 => Val::Literal(instruction.object_site_index() as u32),
        Op::StringConcat => string_concat(pc, instruction, state)?,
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
        (Val::Process, Some("stdin")) => Val::Stdin,
        (Val::Process, Some("stdout")) => Val::Stdout,
        (Val::Argv, Some("length")) => Val::Int32,
        (Val::Console, Some("log")) => Val::Log,
        (Val::Module(namespace), Some(name)) => super::kinds::module_export(namespace.as_ref(), name)?,
        (Val::Readline, Some("history")) => Val::History,
        (Val::History, Some("join")) => Val::HostFunction(super::kinds::HostFunction::ReadlineHistoryJoin),
        (Val::Text(_) | Val::Line | Val::Argument, Some("startsWith")) => Val::HostFunction(super::kinds::HostFunction::TextStartsWith),
        (Val::Readline, Some("question")) => Val::HostFunction(super::kinds::HostFunction::ReadlineQuestion),
        (Val::Readline, Some("setPrompt")) => Val::HostFunction(super::kinds::HostFunction::ReadlineSetPrompt),
        (Val::Readline, Some("prompt")) => Val::HostFunction(super::kinds::HostFunction::ReadlinePrompt),
        (Val::Readline, Some("on")) => Val::HostFunction(super::kinds::HostFunction::ReadlineOn),
        (Val::Readline, Some("close")) => Val::HostFunction(super::kinds::HostFunction::ReadlineClose),
        (base, name) => return Err(format!("the field {name:?} of {base:?}")),
    })
}

/// The element of `process.argv` a numeric index reads.
fn element(cx: &Context<'_>, state: &[Val], instruction: WideInstruction) -> Result<Val, String> {
    match (operand(cx, state, instruction.operand_b())?, operand(cx, state, instruction.operand_c())?) {
        (Val::Argv, index) if index.rank().is_some() => Ok(Val::Argument),
        (Val::Array(function, pc), Val::Int32 | Val::Exact(_)) => {
            let index = static_index(cx, instruction.operand_c()).ok_or("an element at an index the build does not know")?;
            Ok(cx.facts.element((function, pc), index).cloned().unwrap_or(Val::Unset))
        }
        (Val::Array(function, pc), Val::Masked(mask)) => super::union::masked_element(cx, (function, pc), mask),
        (Val::Array(..), Val::Unset) => Ok(Val::Unset),
        (base, _) => Err(format!("an element of {base:?}")),
    }
}

/// The index a register operand holds where the build fixes it: the register's only writer in
/// the function is a constant load of a whole number (its kind, an int32 where it is read, rules
/// out the paths that skip the load), so an element read at it needs no bounds test.
pub(super) fn static_index(cx: &Context<'_>, operand: Operand) -> Option<usize> {
    let register = operand.register_index()?;
    let mut writers = cx.bodies.code(cx.function).iter().copied().filter(|instruction| instruction.written_registers().any(|written| written == register));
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

/// The kind `++` or `--` defines: an int32 where a branch bounds an increment (`Val::Bounded`) or
/// the operand's magnitude keeps the step inside int32 (`Val::Exact`), else a Number.
pub(super) fn inc_dec(state: &[Val], instruction: WideInstruction) -> Result<Val, String> {
    Ok(match register(state, instruction.register_b())? {
        Val::Bounded if instruction.boolean_flag() == Some(false) => Val::Int32,
        kind @ (Val::Exact(_) | Val::Masked(_)) if instruction.boolean_flag().is_some() => match kind.magnitude() {
            Some(bits) if bits + 1 < INT32_BITS => Val::Exact(bits + 1),
            _ => Val::Number,
        },
        Val::Int32 | Val::Bounded | Val::Number if instruction.boolean_flag().is_some() => Val::Number,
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
    if left.rank().is_some() && right.rank().is_some() {
        if comparison(operator, &left, &right).is_ok() {
            return Ok(Val::Boolean);
        }
        let constants = [constant_number(cx, instruction.operand_b()), constant_number(cx, instruction.operand_c())];
        let truncated = cx.bodies.truncated(cx.function, pc);
        return number(instruction, (&left, &right), constants, truncated).map(|(_, kind)| kind).ok_or_else(|| format!("binary operator {operator}"));
    }
    if operator != B::Addition as u32 {
        return Err(format!("binary operator {operator} of {left:?} and {right:?}"));
    }
    let mut pieces = pieces_of(pc, 0, left)?;
    pieces.extend(pieces_of(pc, 1, right)?);
    Ok(Val::Concat(pieces.into()))
}

/// A `StringConcat`: each register of the window in order, a known text or a runtime piece.
fn string_concat(pc: usize, instruction: WideInstruction, state: &[Val]) -> Result<Val, String> {
    let window = instruction.register_window();
    let mut pieces = Vec::new();
    for at in 0..window.count {
        match register(state, window.base + at)? {
            Val::Text(text) => pieces.push(Piece::Text(text)),
            Val::Undefined => pieces.push(Piece::Text("undefined".into())),
            Val::Concat(inner) => pieces.extend(inner.iter().cloned()),
            value => pieces.push(Piece::Value { pc: pc as u32, side: at as u8, kind: value }),
        }
    }
    Ok(Val::Concat(pieces.into()))
}
/// The parts `value`, the `+` at `pc`'s operand `side` (0 left, 1 right), adds to its string.
fn pieces_of(pc: usize, side: u8, value: Val) -> Result<Vec<Piece>, String> {
    Ok(match value {
        Val::Text(text) => vec![Piece::Text(text)],
        Val::Concat(pieces) => pieces.to_vec(),
        Val::Undefined => vec![Piece::Text("undefined".into())],
        Val::Int32 | Val::Bounded | Val::Masked(_) | Val::Wrapped(_) | Val::Exact(_) | Val::Argument | Val::Line =>
            vec![Piece::Value { pc: pc as u32, side, kind: value }],
        other => return Err(format!("a string of {other:?}")),
    })
}

/// The value a call defines: `console.log`'s `undefined`, or what a known closure returns.
pub(super) fn call(cx: &Context<'_>, state: &[Val], pc: usize, instruction: WideInstruction, calls: &mut Vec<super::kinds::Call>) -> Result<Val, String> {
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
        Val::Method(atom) => super::union::call(cx, state, pc, instruction, atom, arguments, calls),
        Val::HostFunction(super::kinds::HostFunction::ReadlineCreateInterface) => Ok(Val::Readline),
        Val::HostFunction(super::kinds::HostFunction::ReadlineQuestion) => Ok(Val::Line),
        Val::HostFunction(super::kinds::HostFunction::ReadlineHistoryJoin) => Ok(Val::Line),
        Val::HostFunction(super::kinds::HostFunction::TextStartsWith) => Ok(Val::Boolean),
        Val::HostFunction(super::kinds::HostFunction::ReadlineOn) => {
            let event = arguments.first().ok_or("a listener without an event")?;
            let callback = arguments.get(1).ok_or("a listener without a callback")?;
            let (Val::Text(event), Val::Closure(function)) = (event, callback) else {
                return Err(format!("a listener of {event:?} and {callback:?}"));
            };
            let params = match event.as_ref() {
                "line" => vec![Val::Line],
                "close" => Vec::new(),
                other => return Err(format!("a readline event {other:?}")),
            };
            calls.push((*function, params, Val::Undefined));
            Ok(Val::Undefined)
        }
        Val::HostFunction(
            super::kinds::HostFunction::ReadlineSetPrompt
            | super::kinds::HostFunction::ReadlinePrompt
            | super::kinds::HostFunction::ReadlineClose,
        ) => Ok(Val::Undefined),
        Val::Unset => Ok(Val::Unset),
        callee => Err(format!("a call of {callee:?}")),
    }
}

/// Whether `function` reads its `this` (a `this` load, field read or field store).
pub(super) fn reads_this(cx: &Context<'_>, function: u32) -> bool {
    cx.bodies.code(function).iter().any(|instruction| match instruction.op() {
        Op::LoadThis | Op::SetThisField => true,
        Op::GetField => matches!(instruction.field_lookup(), Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) if base == quench_runtime::bytecode::FieldBase::THIS),
        _ => false,
    })
}

/// Whether `console.log` writes `value` as a residual line keeps it.
pub(super) fn printable(value: &Val) -> Result<(), String> {
    match value {
        Val::Text(_) | Val::Concat(_) | Val::Int32 | Val::Bounded | Val::Masked(_) | Val::Wrapped(_) | Val::Exact(_)
        | Val::Argument | Val::Line | Val::Undefined | Val::Unset => Ok(()),
        other => Err(format!("console.log of {other:?}")),
    }
}

/// Whether the operator code `operator` is `op`.
pub(super) fn is_op(operator: u32, op: B) -> bool {
    operator == op as u32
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
