//! The value a call defines: script calls, forwarded calls, intrinsic calls, and a function's arguments.
use super::math::to_number;
use super::methods::{char_code_call, join_call, number_method_call, pop_call, push_call};
use super::values::pieces_of;
use super::*;

/// The value a call defines: `console.log`'s `undefined`, or what a known closure returns.
pub(crate) fn call(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
    out: &mut Out,
) -> Result<Val, String> {
    if instruction.direct_eval() {
        return Err("a direct eval".into());
    }
    let window = instruction.call_window();
    let arguments = (0..window.count)
        .map(|at| register(state, window.base + at))
        .collect::<Result<Vec<_>, _>>()?;
    match register(state, instruction.register_b())? {
        Val::Log => log_call(&arguments),
        callee @ (Val::Closure(function) | Val::Bound(function)) => closure_call(
            cx,
            state,
            pc,
            instruction,
            &callee,
            function,
            arguments,
            out,
        ),
        Val::Closures(functions, false) => {
            closure_set_call(cx, state, instruction, &functions, arguments, out)
        }
        Val::Method(atom) => {
            union::call(cx, state, pc, instruction, atom, arguments, &mut out.calls)
        }
        Val::Invoke(function) => invoke_call(cx, pc, function, arguments, out),
        callee => intrinsic_call(cx, state, pc, instruction, callee, arguments, out),
    }
}

/// `console.log`'s call: each argument a residual line keeps (`printable`), and its value `undefined`.
fn log_call(arguments: &[Val]) -> Result<Val, String> {
    for argument in arguments {
        printable(argument)?;
    }
    Ok(Val::Undefined)
}

/// A call of a closure or a bound function (`callee`, whose function is `function`): its `this` and arguments are recorded
/// for the callee, and the call answers what the callee returns. A plain closure's call site takes a copy of it; a bound
/// one's passes its maker's record.
fn closure_call(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
    callee: &Val,
    function: u32,
    arguments: Vec<Val>,
    out: &mut Out,
) -> Result<Val, String> {
    let function = cx.bodies.callee(cx.function, pc, function);
    let site = matches!(callee, Val::Closure(_)).then_some((cx.function, pc as u32));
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

/// One of a closure set's calls: each function's call, and the join of what they return.
fn closure_set_call(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
    functions: &[u32],
    arguments: Vec<Val>,
    out: &mut Out,
) -> Result<Val, String> {
    let mut returns = Val::Unset;
    for function in functions.iter().copied() {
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

/// `f.call(receiver, ...)` (`Val::Invoke`): `f`'s call with its first argument as `this` and the rest as its arguments.
fn invoke_call(
    cx: &Context<'_>,
    pc: usize,
    function: u32,
    arguments: Vec<Val>,
    out: &mut Out,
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

/// A call of an intrinsic, by its callee: a global function, a method of a value, or `undefined` of an unsolved callee.
/// Any other callee is an edge the stdin lines answer (`stdin_lines::call`).
fn intrinsic_call(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
    callee: Val,
    arguments: Vec<Val>,
    out: &mut Out,
) -> Result<Val, String> {
    match callee {
        Val::Unset => Ok(Val::Unset),
        Val::Constructor(_) | Val::Builtin(_) | Val::MathFunction(_) => {
            global_call(cx, state, pc, instruction, callee, arguments, out)
        }
        Val::NumberMethod(index) => number_method_call(state, instruction, index, &arguments),
        Val::CharCodeAt => char_code_call(cx, state, pc, instruction, &arguments),
        Val::Push(site) => push_call(cx, site, &arguments, out),
        Val::Pop(site) => pop_call(cx, site, out),
        Val::Join(site) => join_call(cx, site, &arguments),
        callee => stdin_lines::call(cx, &callee, &arguments),
    }
}

/// A call of a global function: a failure constructor's (`heap::failure`), `String`, a builtin of the global object
/// (`builtins::call`), or a function of `Math`, which reads the Numbers of its arguments (`to_number`) and answers one.
fn global_call(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
    callee: Val,
    arguments: Vec<Val>,
    out: &mut Out,
) -> Result<Val, String> {
    match callee {
        Val::Constructor(intrinsic) if heap::ERRORS.contains(&intrinsic) => {
            heap::failure(state, instruction.call_window())
        }
        Val::Constructor(Intrinsic::String) => string_call(pc, &arguments),
        Val::Builtin(native) => builtins::call(native, &arguments),
        Val::MathFunction(_) => {
            for argument in &arguments {
                to_number(cx, argument, &mut out.calls)?;
            }
            Ok(Val::Number)
        }
        callee => stdin_lines::call(cx, &callee, &arguments),
    }
}

/// `String(value)` of a primitive is its text: the value as a concatenation's one part (`pieces_of`).
fn string_call(pc: usize, arguments: &[Val]) -> Result<Val, String> {
    match arguments.first() {
        None => Ok(Val::Text("".into())),
        Some(Val::Unset) => Ok(Val::Unset),
        Some(value) => Ok(Val::Concat(pieces_of(pc, 0, value.clone())?.into())),
    }
}

/// `f.apply(t, arguments)` (`CallForwardingArguments`) of a closure `f`: `f`'s call with `t` as `this` and the
/// arguments the function was called with, its parameters at its count (a constant of each copy, `Argc`).
pub(crate) fn forwarding_call(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
    out: &mut Out,
) -> Result<Val, String> {
    let function = match register(state, instruction.register_b())? {
        Val::Apply(function) => cx.bodies.callee(cx.function, pc, function),
        Val::Unset => return Ok(Val::Unset),
        other => return Err(format!("a forwarding call of {other:?}")),
    };
    let Some(count) = argument_count(cx)? else {
        return Ok(Val::Unset);
    };
    let params = &cx.functions[cx.function as usize]
        .as_ref()
        .ok_or("a forwarding call of no function")?
        .params;
    let arguments = params
        .get(..count)
        .ok_or("an argument past the parameters")?
        .to_vec();
    let window = instruction.call_window();
    let this = match (reads_this(cx, function), window.count) {
        (false, _) => Val::Undefined,
        (true, 0) => return Err("a forwarding call with no receiver".into()),
        (true, _) => register(state, window.base)?,
    };
    out.calls
        .push((function, arguments, this, Some((cx.function, pc as u32))));
    Ok(returns_of(cx, function))
}

/// What a known function returns (`Val::Unset` where no round has solved it).
fn returns_of(cx: &Context<'_>, function: u32) -> Val {
    cx.functions
        .get(function as usize)
        .and_then(Option::as_ref)
        .map_or(Val::Unset, |known| known.returns.clone())
}

/// The argument count of the function `cx` is in (`Argc`): `None` where no call has reached it.
fn argument_count(cx: &Context<'_>) -> Result<Option<usize>, String> {
    match cx
        .functions
        .get(cx.function as usize)
        .and_then(Option::as_ref)
        .map(|kinds| kinds.argc)
    {
        Some(Argc::Count(count)) => Ok(Some(count)),
        Some(Argc::Varies) => {
            Err("an arguments read of a function its calls pass several counts to".into())
        }
        Some(Argc::Unset) | None => Ok(None),
    }
}

/// `ArgumentsLength`: the count the function's calls pass, a constant of each copy (`group_by_count`).
pub(super) fn arguments_length(cx: &Context<'_>) -> Result<Val, String> {
    Ok(match argument_count(cx)? {
        Some(count) => Val::Int(IntRange::singleton(count as i64)),
        None => Val::Unset,
    })
}

/// `ArgumentGet` at an index the analysis bounds within the count: the join of the parameters it may read (each
/// positional argument is one of the function's parameters).
pub(super) fn argument_get(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Result<Val, String> {
    let Some(count) = argument_count(cx)? else {
        return Ok(Val::Unset);
    };
    let index = match register(state, instruction.register_b())? {
        Val::Int(index) => index,
        Val::Unset => return Ok(Val::Unset),
        other => return Err(format!("an argument index of {other:?}")),
    };
    if index.min < 0 || index.max >= count as i64 {
        return Err("an argument index the analysis does not bound by the count".into());
    }
    let params = &cx.functions[cx.function as usize]
        .as_ref()
        .ok_or("an argument read of no function")?
        .params;
    (index.min..=index.max).try_fold(Val::Unset, |joined, at| {
        let param = params
            .get(at as usize)
            .ok_or("an argument past the parameters")?;
        Ok(joined.join(param))
    })
}

/// Whether `function` reads its `this`: the engine's one fact of it (`bytecode::activation_reads_this`).
pub(crate) fn reads_this(cx: &Context<'_>, function: u32) -> bool {
    quench_runtime::bytecode::activation_reads_this(
        cx.program,
        cx.program.function(cx.bodies.origin(function)),
    )
}

/// Whether `console.log` writes `value` as a residual line keeps it.
pub(crate) fn printable(value: &Val) -> Result<(), String> {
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
