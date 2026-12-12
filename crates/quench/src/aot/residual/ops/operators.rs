//! Unary and binary operators, typeof, concatenation and console printing.
use super::*;

/// The constant number `operand` names, if it is one: a Number, or a Lua integer or float (`Constant::ExactInt64`,
/// `Constant::Float64`), whose kind (`kinds::constant`) holds its subtype.
pub(in crate::aot::residual) fn constant_number(cx: &Context<'_>, operand: Operand) -> Option<f64> {
    use quench_runtime::bytecode::Constant;
    match (
        operand.kind(),
        cx.program.constants.get(usize::from(operand.payload())),
    ) {
        (Some(OperandKind::Constant), Some(Constant::Number(number) | Constant::Float64(number))) => {
            Some(*number)
        }
        (Some(OperandKind::Constant), Some(Constant::ExactInt64(integer))) => Some(*integer as f64),
        _ => None,
    }
}

/// `typeof x === TYPEOF_NAMES[index]` (`!==` where `negated`): a boolean the build knows of a kind that decides its
/// `typeof`, and a dynamic word's tag's answer, read where it runs (`Emitter::typeof_tested`).
pub(in crate::aot::residual) fn typeof_tested(
    index: usize,
    negated: bool,
    operand: Val,
) -> Result<Val, String> {
    match operand {
        Val::Unset => Ok(Val::Unset),
        Val::Dynamic(..) => Ok(Val::Boolean),
        // A string or an absent value: no other name's test holds.
        Val::NullishStr
            if !["string", "object", "undefined"]
                .contains(&quench_runtime::bytecode::TYPEOF_NAMES[index]) =>
        {
            Ok(Val::Bool(negated))
        }
        operand => {
            let name = typeof_name(&operand).ok_or_else(|| format!("typeof of {operand:?}"))?;
            Ok(Val::Bool(
                (quench_runtime::bytecode::TYPEOF_NAMES[index] == name) != negated,
            ))
        }
    }
}

pub(in crate::aot::residual) fn unary(operator: u32, operand: Val) -> Result<Val, String> {
    if let Some((index, negated)) = quench_runtime::bytecode::typeof_test(operator) {
        return typeof_tested(index, negated, operand);
    }
    match (operand, operator) {
        (Val::Unset, _) => Ok(Val::Unset),
        (value, op) => match unary_value(op, &value) {
            Some(result) => result,
            None => Err(format!("unary operator {op} of {value:?}")),
        },
    }
}

/// The value of a unary operator of `value` where its kind decides it: `typeof`, a string part's own value, or the
/// kind a numeric or logical operator defines (`unary_kind`). `None` where none does.
fn unary_value(op: u32, value: &Val) -> Option<Result<Val, String>> {
    // `typeof` of a kind that decides it: the text, which the build holds whole.
    if op == U::Typeof as u32 {
        return Some(
            typeof_name(value)
                .map(|name| Val::Text(name.into()))
                .ok_or_else(|| format!("typeof of {value:?}")),
        );
    }
    // The index of `typeof`'s name (`UNARY_TYPEOF_INDEX`, a Lua `for` loop's guard) of a kind that decides it: an int32
    // the build holds.
    if op == quench_runtime::bytecode::UNARY_TYPEOF_INDEX {
        return Some(
            typeof_name(value)
                .and_then(quench_runtime::bytecode::typeof_name_index)
                .map(|index| Val::Int(IntRange::singleton(index as i64)))
                .ok_or_else(|| format!("typeof of {value:?}")),
        );
    }
    // A string chain's or a template's part: the part itself where ToString of it runs no guest code (a primitive,
    // which its piece converts where the concatenation is written).
    if (op == quench_runtime::bytecode::UNARY_ADD_OPERAND_STRING
        || op == quench_runtime::bytecode::UNARY_TO_STRING_PRIMITIVE)
        && pieces_of(0, 0, *value).is_ok()
    {
        return Some(Ok(*value));
    }
    unary_kind(op, value).map(Ok)
}

/// The kind a logical, sign or bitwise operator of `value` defines, where its kind decides it.
fn unary_kind(op: u32, value: &Val) -> Option<Val> {
    // `!x` of a kind that decides its truthiness is a boolean the build knows; of a boolean or an object that may
    // be null, the byte its truthiness row tests (`register_frame::logical_not`).
    if op == U::LogicalNot as u32 {
        return logical_not_kind(value);
    }
    if op == U::UnaryPlus as u32 {
        return match value {
            Val::Argument => Some(Val::Number),
            value if value.rank().is_some() => Some(*value),
            _ => None,
        };
    }
    // `-undefined` is NaN, a Number, as `-` of an `undefined` element's NaN is (`NumberOptional`'s own read).
    if op == U::UnaryNegation as u32 && value.numeric_or_undefined() {
        return Some(super::rows::negation(value).unwrap_or(Val::Number));
    }
    if op == U::BitwiseNot as u32 {
        return bitwise_not_kind(value);
    }
    None
}

/// The kind of `!value`: a boolean the build knows where the truthiness decides it; of a boolean or an object that may
/// be null, the boolean's byte.
fn logical_not_kind(value: &Val) -> Option<Val> {
    match value.truth() {
        Some(truth) => Some(Val::Bool(!truth)),
        None if *value == Val::Boolean || value.is_pointer() => Some(Val::Boolean),
        None => None,
    }
}

/// The kind of `~value` of an int32 (ToInt32 is the identity on it): its row's.
fn bitwise_not_kind(value: &Val) -> Option<Val> {
    if value.rank() != Some(RANK_INT32) || matches!(value, Val::Wrapped(_)) {
        return None;
    }
    super::rows::complement(value)
}

/// The name `typeof` yields for a value of `kind`, where the kind decides it.
pub(in crate::aot::residual) fn typeof_name(kind: &Val) -> Option<&'static str> {
    Some(match kind {
        Val::Undefined => "undefined",
        Val::Boolean | Val::Bool(_) => "boolean",
        Val::Text(_) | Val::Concat(_) | Val::Argument | Val::Bytes | Val::Str => "string",
        Val::Closure(_)
        | Val::Bound(_)
        | Val::Closures(_, false)
        | Val::Push(_)
        | Val::Pop(_)
        | Val::Join(_)
        | Val::Log
        | Val::LogBind
        | Val::Invoke(_)
        | Val::Apply(_)
        | Val::Constructor(_) => "function",
        kind if kind.host_method() => "function",
        kind if kind.rank().is_some() => "number",
        kind if kind.class().is_some() || kind.objects().is_some() => "object",
        Val::Null
        | Val::Array(..)
        | Val::Arrays(_)
        | Val::Prototype(_)
        | Val::Process
        | Val::Math
        | Val::Date
        | Val::Failure
        | Val::Console => "object",
        _ => return None,
    })
}

/// A binary operator's value: numeric arithmetic, or a string built by `+`.
pub(in crate::aot::residual) fn binary(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    state: &[Val],
) -> Result<Val, String> {
    let (left, right) = (
        operand(cx, state, instruction.operand_b())?,
        operand(cx, state, instruction.operand_c())?,
    );
    let operator = instruction.binary_operator();
    // A value no round has solved yet (a call before its callee's return is known).
    if left == Val::Unset || right == Val::Unset {
        return Ok(Val::Unset);
    }
    // A comparison the kinds decide is a boolean the build holds; one a value test answers a Boolean.
    if let Some(holds) = decided(cx.facts, operator, &left, &right) {
        return Ok(Val::Bool(holds));
    }
    if tested_by_value(cx.facts, operator, &left, &right) {
        return Ok(Val::Boolean);
    }
    let (left, right) = numeric_pair(&cx.facts.run, operator, &left, &right);
    // A comparison of words `comparison` reads (numbers, or addresses and `undefined`) is a Boolean.
    if compared_rank(&cx.facts.run, operator, &left, &right).is_some() {
        return Ok(Val::Boolean);
    }
    if left.rank().is_some() && right.rank().is_some() {
        return number_at(cx, (pc, instruction), (&left, &right))
            .map(|(_, kind)| kind)
            .ok_or_else(|| format!("binary operator {operator}"));
    }
    concatenation(pc, operator, left, right)
}

/// `number` of the numeric `Binary` at `pc` over `kinds`: with its constant operands, and whether every use of its
/// value truncates it.
pub(in crate::aot::residual) fn number_at(
    cx: &Context<'_>,
    (pc, instruction): (usize, WideInstruction),
    kinds: (&Val, &Val),
) -> Option<(NumberOperation, Val)> {
    let constants = [
        constant_number(cx, instruction.operand_b()),
        constant_number(cx, instruction.operand_c()),
    ];
    let truncated = cx.bodies.truncated(cx.function, pc);
    number(&cx.facts.run, instruction, kinds, constants, truncated)
}

/// The string `+` at `pc` builds of `left` and `right`, where ToPrimitive leaves a string on a side; else it adds
/// (`undefined + 1` is NaN), which the build does not hold.
pub(in crate::aot::residual) fn concatenation(
    pc: usize,
    operator: u32,
    left: Val,
    right: Val,
) -> Result<Val, String> {
    let stringy = |kind: &Val| {
        matches!(
            kind,
            Val::Text(_) | Val::Concat(_) | Val::Str | Val::Argument | Val::Bytes | Val::Failure
        )
    };
    if operator == quench_runtime::vm::operations::BINARY_OP_CONCAT {
        return lua_concatenation(pc, left, right);
    }
    if operator != B::Addition as u32 || !(stringy(&left) || stringy(&right)) {
        return Err(format!(
            "binary operator {operator} of {left:?} and {right:?}"
        ));
    }
    let mut pieces = pieces_of(pc, 0, left)?;
    pieces.extend(pieces_of(pc, 1, right)?);
    Ok(Val::Concat(pieces.into()))
}

/// Lua's `..` at `pc` of `left` and `right` (`Vm::extended_concat`): the string of each side's text, where each is a
/// Lua text (`lua_text`).
fn lua_concatenation(pc: usize, left: Val, right: Val) -> Result<Val, String> {
    let mut pieces = Vec::new();
    for (side, kind) in [(0, left), (1, right)] {
        if !lua_text(&kind) {
            return Err(format!("a Lua concatenation of {kind:?}"));
        }
        pieces.extend(pieces_of(pc, side, kind)?);
    }
    Ok(Val::Concat(pieces.into()))
}

/// Whether Lua's `tostring` of a value of `kind` is the text the residual writes of it: a string's bytes (an ASCII
/// text's, whose bytes are its units), an integer's `%d`, which an int32's ECMAScript text is, and a concatenation of
/// those. A float's `%.14g` and `nil`'s text are not.
pub(in crate::aot::residual) fn lua_text(kind: &Val) -> bool {
    match kind {
        Val::Text(text) => text.get().is_ascii(),
        Val::Concat(pieces) => pieces.get().iter().all(|piece| match piece {
            Piece::Text(text) => text.is_ascii(),
            Piece::Value { kind, .. } => lua_text(kind),
        }),
        Val::Int(_) | Val::Below(..) | Val::Length(_) | Val::Str | Val::Bytes => true,
        _ => false,
    }
}

/// The parts `value`, the `+` at `pc`'s operand `side` (0 left, 1 right), adds to its string.
pub(in crate::aot::residual) fn pieces_of(
    pc: usize,
    side: u8,
    value: Val,
) -> Result<Vec<Piece>, String> {
    Ok(match value {
        Val::Text(text) => vec![Piece::Text(text.get())],
        Val::Concat(pieces) => pieces.get().to_vec(),
        Val::Undefined => vec![Piece::Text("undefined".into())],
        Val::Int(_)
        | Val::Number
        | Val::Real(..)
        | Val::Integer(_)
        | Val::Length(_)
        | Val::Below(..)
        | Val::Argument
        | Val::Optional(..)
        | Val::NumberOptional(_)
        | Val::Bytes => {
            vec![Piece::Value {
                pc: pc as u32,
                side,
                kind: value,
            }]
        }
        // An error's ToString (`Error.prototype.toString`): its text, built where the concatenation captures it
        // (`Emitter::error_text`). A string value: its bytes past its length word (`Emitter::capture`).
        Val::Str | Val::Failure => vec![Piece::Value {
            pc: pc as u32,
            side,
            kind: Val::Bytes,
        }],
        other => return Err(format!("a string of {other:?}")),
    })
}

/// Whether `console.log` writes `value` as a residual line keeps it.
pub(in crate::aot::residual) fn printable(value: &Val) -> Result<(), String> {
    match value {
        Val::Text(_)
        | Val::Concat(_)
        | Val::Int(_)
        | Val::Length(_)
        | Val::Below(..)
        | Val::Argument
        | Val::Bytes
        | Val::Str
        | Val::Number
        | Val::Real(..)
        | Val::Integer(_)
        | Val::Undefined
        | Val::Bool(_)
        | Val::Boolean
        | Val::Unset => Ok(()),
        other => Err(format!("console.log of {other:?}")),
    }
}
