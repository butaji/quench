//! Calls: a closure's or a bound one's, a closure set's, a host function's, and the methods of the values a residual
//! image holds (`Number.prototype`, the text methods, a growing array's `push`, `pop` and `join`).
use super::*;

/// The value a call defines: `console.log`'s `undefined`, or what a known closure returns.
pub(in crate::aot::residual) fn call(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
    out: &mut super::kinds::Out,
) -> Result<Val, String> {
    if instruction.direct_eval() {
        return Err("a direct eval".into());
    }
    let window = instruction.call_window();
    let arguments = (0..window.count)
        .map(|at| register(state, window.base + at))
        .collect::<Result<Vec<_>, _>>()?;
    match register(state, instruction.register_b())? {
        Val::Closure(function) => closure_call(
            cx,
            state,
            (pc, instruction),
            out,
            (function, true),
            arguments,
        ),
        Val::Bound(function) => closure_call(
            cx,
            state,
            (pc, instruction),
            out,
            (function, false),
            arguments,
        ),
        Val::Closures(functions, false) => {
            closures_call(cx, state, instruction, out, functions, arguments)
        }
        Val::Invoke(function) => invoke_call(cx, pc, out, function, arguments),
        Val::Method(atom) => {
            super::union::call(cx, state, pc, instruction, atom, arguments, &mut out.calls)
        }
        Val::Unset => Ok(Val::Unset),
        Val::Constructor(intrinsic) if super::heap::ERRORS.contains(&intrinsic) => {
            super::heap::failure(state, window)
        }
        callee => method_call(cx, state, (pc, instruction), out, callee, arguments),
    }
}

/// The answer of a call of a closure, or of a bound one (`plain` is the closure, whose call site can take a copy of
/// it; a bound one's passes its maker's record): its `this` is the receiver register where the function reads it.
fn closure_call(
    cx: &Context<'_>,
    state: &[Val],
    (pc, instruction): (usize, WideInstruction),
    out: &mut super::kinds::Out,
    (function, plain): (u32, bool),
    arguments: Vec<Val>,
) -> Result<Val, String> {
    let function = cx.bodies.callee(cx.function, pc, function);
    super::overwritten::observe(cx, pc, state, instruction, function);
    let site = plain.then_some((cx.function, pc as u32));
    // Its `this`: the receiver register (`undefined` for a plain call), as the engine reads it.
    let this = if reads_this(cx, function) {
        register(state, instruction.register_c())?
    } else {
        Val::Undefined
    };
    out.calls.push((function, arguments, this, site));
    // An async function's call answers its promise, which nothing here reads (`stdin_lines::admitted`).
    if cx.program.function(cx.bodies.origin(function)).is_async {
        return Ok(Val::Top);
    }
    Ok(returns_of(cx, function))
}

/// One of a closure set: each function's call, and the join of what they return.
fn closures_call(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
    out: &mut super::kinds::Out,
    functions: Held<[u32]>,
    arguments: Vec<Val>,
) -> Result<Val, String> {
    let mut returns = Val::Unset;
    for function in functions.get().iter().copied() {
        let this = if reads_this(cx, function) {
            register(state, instruction.register_c())?
        } else {
            Val::Undefined
        };
        out.calls.push((function, arguments.clone(), this, None));
        returns = returns.join(&returns_of(cx, function));
    }
    Ok(returns)
}

/// `f.call(receiver, ...)`: `f`'s call with its first argument as `this` and the rest as its arguments.
fn invoke_call(
    cx: &Context<'_>,
    pc: usize,
    out: &mut super::kinds::Out,
    function: u32,
    arguments: Vec<Val>,
) -> Result<Val, String> {
    let function = cx.bodies.callee(cx.function, pc, function);
    let mut arguments = arguments.into_iter();
    let receiver = arguments.next().unwrap_or(Val::Undefined);
    let this = if reads_this(cx, function) {
        receiver
    } else {
        Val::Undefined
    };
    out.calls.push((
        function,
        arguments.collect(),
        this,
        Some((cx.function, pc as u32)),
    ));
    Ok(returns_of(cx, function))
}

/// A method of a value the residual holds: a `Number.prototype` method, a text method, or a growing array's `push`,
/// `pop` or `join`. Any other callee is a host one (`builtin_call`).
fn method_call(
    cx: &Context<'_>,
    state: &[Val],
    (pc, instruction): (usize, WideInstruction),
    out: &mut super::kinds::Out,
    callee: Val,
    arguments: Vec<Val>,
) -> Result<Val, String> {
    match callee {
        Val::NumberMethod(index) => number_method_call(state, instruction, index, &arguments),
        Val::CharCodeAt => char_code_at_call(cx, state, (pc, instruction), &arguments),
        Val::CharAt => char_at_call(state, instruction, &arguments),
        Val::Substr => substr_call(state, instruction, &arguments),
        Val::Push(site) => push_call(cx, site, &arguments, out),
        Val::Pop(site) => pop_call(cx, site, out),
        Val::Join(site) => join_call(cx, site, &arguments),
        callee => builtin_call(cx, pc, out, callee, arguments),
    }
}

/// A host callee's call: `console.log`, a bound `console.log` of at most its receiver, the intrinsic `String`, a builtin
/// of the global object, a `Math` function, else a stdin-lines callee (`stdin_lines::call`).
fn builtin_call(
    cx: &Context<'_>,
    pc: usize,
    out: &mut super::kinds::Out,
    callee: Val,
    arguments: Vec<Val>,
) -> Result<Val, String> {
    match callee {
        Val::Log => log_call(&arguments),
        // A bound argument past `this` would prefix every line the bound function prints.
        Val::LogBind if arguments.len() <= 1 => Ok(Val::Log),
        // `String(value)` of a primitive is its text: the value as a concatenation's one part (`pieces_of`).
        Val::Constructor(Intrinsic::String) => string_call(pc, &arguments),
        // A builtin of the global object answers from its argument kinds (`builtins::call`).
        Val::Builtin(native) => builtins::call(native, &arguments),
        // A function of `Math` reads the Numbers of its arguments (`to_number`) and answers one.
        Val::MathFunction(_) => math_call(cx, &arguments, out),
        callee => super::stdin_lines::call(cx, &callee, &arguments),
    }
}

/// `console.log` of `arguments`: `undefined`, where each one is a value a residual line keeps (`printable`).
fn log_call(arguments: &[Val]) -> Result<Val, String> {
    for argument in arguments {
        printable(argument)?;
    }
    Ok(Val::Undefined)
}

/// `String(value)`: the value's text, as a concatenation holds its part (`pieces_of`).
fn string_call(pc: usize, arguments: &[Val]) -> Result<Val, String> {
    match arguments.first() {
        None => Ok(Val::Text("".into())),
        Some(Val::Unset) => Ok(Val::Unset),
        Some(value) => Ok(Val::Concat(pieces_of(pc, 0, value.clone())?.into())),
    }
}

/// `ToNumber` of each argument of a `Math` function (`to_number`), which answers a Number.
fn math_call(cx: &Context<'_>, arguments: &[Val], out: &mut super::kinds::Out) -> Result<Val, String> {
    for argument in arguments {
        to_number(cx, argument, &mut out.calls)?;
    }
    Ok(Val::Number)
}

/// A call of a `Number.prototype` method at the digits its argument names: a text an edge row writes, where a range
/// proves the digits in the method's domain.
fn number_method_call(
    state: &[Val],
    instruction: WideInstruction,
    index: u8,
    arguments: &[Val],
) -> Result<Val, String> {
    let receiver = register(state, instruction.register_c())?;
    let (least, most) = NUMBER_METHODS
        .get(usize::from(index))
        .map_or((0, 0), |(_, _, least, most)| (*least, *most));
    match (receiver, arguments.first()) {
        (Val::Unset, _) | (_, Some(Val::Unset)) => Ok(Val::Unset),
        (receiver, Some(Val::Int(digits)))
            if receiver.rank().is_some() && digits.min >= least && digits.max <= most =>
        {
            Ok(Val::Bytes)
        }
        (receiver, digits) => Err(format!(
            "a Number method of {receiver:?} at digits {digits:?}"
        )),
    }
}

/// `text.charCodeAt(index)` of a text the build holds: the code unit there, Static; or a line's unit at an index a
/// comparison proved below its length (`stdin_lines::LINE_SITE`).
fn char_code_at_call(
    cx: &Context<'_>,
    state: &[Val],
    (pc, instruction): (usize, WideInstruction),
    arguments: &[Val],
) -> Result<Val, String> {
    match (register(state, instruction.register_c())?, arguments.first()) {
        (Val::Unset, _) | (_, Some(Val::Unset)) => Ok(Val::Unset),
        (Val::Text(text), index) => text_unit(&text.get(), index),
        // A line's unit at an index a comparison proved below its length (`stdin_lines::LINE_SITE`).
        (Val::Line, Some(Val::Below(bound, _)))
            if *bound
                == (Bound {
                    site: super::stdin_lines::LINE_SITE,
                    holder: holder(cx, pc, instruction.register_c()),
                }) =>
        {
            Ok(Val::Int(super::stdin_lines::UNITS))
        }
        (receiver, _) => Err(format!("charCodeAt of {receiver:?}")),
    }
}

/// `text.charAt(index)` of a text the build holds (`text_char`).
fn char_at_call(
    state: &[Val],
    instruction: WideInstruction,
    arguments: &[Val],
) -> Result<Val, String> {
    match (register(state, instruction.register_c())?, arguments.first()) {
        (Val::Unset, _) | (_, Some(Val::Unset)) => Ok(Val::Unset),
        (Val::Text(text), index) => text_char(&text.get(), index),
        (receiver, _) => Err(format!("charAt of {receiver:?}")),
    }
}

/// `substr(start)` of an edge row's ASCII string from a Static start at least 0: the bytes past it.
fn substr_call(
    state: &[Val],
    instruction: WideInstruction,
    arguments: &[Val],
) -> Result<Val, String> {
    match (register(state, instruction.register_c())?, arguments) {
        (Val::Unset, _) | (_, [Val::Unset]) => Ok(Val::Unset),
        (Val::Bytes, [Val::Int(start)]) if start.min == start.max && start.min >= 0 => {
            Ok(Val::Bytes)
        }
        (receiver, arguments) => Err(format!("substr of {receiver:?} at {arguments:?}")),
    }
}

/// A push appends one value the array's words hold (a number or a pointer) to an array literal of no elements, and
/// answers its new length. A string is pushed as its string value's word (`Val::Str`, `Emitter::push`).
fn push_call(
    cx: &Context<'_>,
    site: (u32, u32),
    arguments: &[Val],
    out: &mut super::kinds::Out,
) -> Result<Val, String> {
    let [value] = arguments else {
        return Err("a push of other than one value".into());
    };
    if cx.facts.element(site, 0).is_some() {
        return Err("a push to an array literal with elements".into());
    }
    let value = match value {
        value if value.string() || value.held_bytes() => &Val::Str,
        value => value,
    };
    // A number that may be absent is pushed as the word that keeps `undefined` and `null` apart
    // (`Emitter::pushed_word`).
    if !value.numeric_or_undefined() && !value.is_pointer() && *value != Val::Unset {
        return Err(format!("a push of {value:?}"));
    }
    out.facts.push(site, value);
    Ok(Val::Int(
        IntRange::bounds(1, IntRange::FULL.max).unwrap_or(IntRange::FULL),
    ))
}

/// A pop removes a growing array's last value, a pointer, and answers it, or `undefined` where none is left.
fn pop_call(cx: &Context<'_>, site: (u32, u32), out: &mut super::kinds::Out) -> Result<Val, String> {
    if !out.facts.popped.contains(&site) {
        out.facts.popped.push(site);
    }
    match cx.facts.grown(site) {
        None => Ok(Val::Unset),
        Some(values) if values.is_pointer() && !values.string() => {
            Ok(values.join(&Val::Undefined))
        }
        Some(values) => Err(format!("a pop of values of {values:?}")),
    }
}

/// A join of an array of strings with a Static separator (`,` where none is passed): one string.
fn join_call(cx: &Context<'_>, site: (u32, u32), arguments: &[Val]) -> Result<Val, String> {
    match arguments {
        [] | [Val::Text(_)] => {}
        other => return Err(format!("a join with {other:?}")),
    }
    match cx.facts.grown(site) {
        Some(Val::Str) => Ok(Val::Str),
        // No push joined yet this round (a later round's may): nothing so far.
        Some(Val::Unset) | None => Ok(Val::Unset),
        other => Err(format!("a join of an array of {other:?}")),
    }
}

/// The answer of a call of `function` where the kinds know it: its returns, `Unset` where no round has reached it.
pub(super) fn returns_of(cx: &Context<'_>, function: u32) -> Val {
    cx.functions
        .get(function as usize)
        .and_then(Option::as_ref)
        .map_or(Val::Unset, |known| known.returns.clone())
}

/// Whether `function` reads its `this`: the engine's one fact of it (`bytecode::activation_reads_this`).
pub(in crate::aot::residual) fn reads_this(cx: &Context<'_>, function: u32) -> bool {
    quench_runtime::bytecode::activation_reads_this(
        cx.program,
        cx.program.function(cx.bodies.origin(function)),
    )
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
        | Val::Unset => Ok(()),
        other => Err(format!("console.log of {other:?}")),
    }
}
