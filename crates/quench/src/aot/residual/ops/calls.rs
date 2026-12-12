//! The value a call defines: what the callee's kind decides, grouped by the kinds of callee it answers.
use super::*;

type At = (usize, WideInstruction);

/// The value a call defines: `console.log`'s `undefined`, or what a known closure returns.
pub(in crate::aot::residual) fn call(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
    out: &mut crate::aot::residual::kinds::Out,
) -> Result<Val, String> {
    if instruction.direct_eval() {
        return Err("a direct eval".into());
    }
    let arguments = arguments_of(state, instruction)?;
    let callee = register(state, instruction.register_b())?;
    if let Val::Method(atom) = callee {
        return crate::aot::residual::union::call(
            cx,
            state,
            pc,
            instruction,
            atom,
            arguments,
            &mut out.calls,
        );
    }
    let at = (pc, instruction);
    if let Some(value) = known_call(cx, state, at, out, &callee, &arguments)? {
        return Ok(value);
    }
    if let Some(value) = text_call(cx, state, at, &callee, &arguments)? {
        return Ok(value);
    }
    if let Some(value) = builtin_call(cx, state, at, &callee, &arguments)? {
        return Ok(value);
    }
    if let Some(value) = heap_call(cx, &arguments, out, &callee)? {
        return Ok(value);
    }
    super::super::stdin_lines::call(cx, &callee, &arguments)
}

/// The arguments of the call: the registers of its call window.
fn arguments_of(state: &[Val], instruction: WideInstruction) -> Result<Vec<Val>, String> {
    let window = instruction.call_window();
    (0..window.count)
        .map(|at| register(state, window.base + at))
        .collect()
}

/// A call of a callee whose body the build knows: a console method, a regular expression, or a function the calls
/// record (`out.calls`). `None` for any other callee.
fn known_call(
    cx: &Context<'_>,
    state: &[Val],
    (pc, instruction): At,
    out: &mut crate::aot::residual::kinds::Out,
    callee: &Val,
    arguments: &[Val],
) -> Result<Option<Val>, String> {
    Ok(Some(match callee {
        Val::Log | Val::LogBind | Val::Matcher(_) => {
            return console_or_matcher(state, instruction, callee, arguments);
        }
        Val::Closure(function) | Val::Bound(function) => closure_call(
            cx,
            state,
            (pc, instruction),
            out,
            *function,
            arguments,
            matches!(callee, Val::Closure(_)),
        )?,
        // One of a closure set: each function's call, the join of what they return.
        Val::Closures(functions, false) => {
            closure_set(cx, state, instruction, out, &functions.get(), arguments)?
        }
        // `f.call(receiver, ...)`: `f`'s call with its first argument as `this` and the rest as its arguments.
        Val::Invoke(function) => invoke(cx, pc, out, *function, arguments)?,
        // `setmetatable(table, metatable)`: the table, whose class takes the metatable's `__index` as its prototype.
        Val::HostFunction(function) if crate::aot::residual::metatables::sets_metatable(*function) => {
            return crate::aot::residual::metatables::call(cx, (pc, instruction), out, arguments).map(Some);
        }
        _ => return Ok(None),
    }))
}

/// A call of `console`'s log or of a bound log, or of a regular expression's method. `None` for any other callee.
fn console_or_matcher(
    state: &[Val],
    instruction: WideInstruction,
    callee: &Val,
    arguments: &[Val],
) -> Result<Option<Val>, String> {
    Ok(Some(match callee {
        Val::Log => console_log(arguments)?,
        // A bound argument past `this` would prefix every line the bound function prints.
        Val::LogBind if arguments.len() <= 1 => Val::Log,
        Val::Matcher(method) => crate::aot::residual::regexp::call(
            *method,
            &register(state, instruction.register_c())?,
            arguments,
        )?,
        _ => return Ok(None),
    }))
}

/// `console.log` of arguments a residual line keeps: it answers `undefined`.
fn console_log(arguments: &[Val]) -> Result<Val, String> {
    for argument in arguments {
        printable(argument)?;
    }
    Ok(Val::Undefined)
}

/// The value of the call of one closure at `pc`: a plain closure's call site is recorded, a bound one's passes its
/// maker's record.
fn closure_call(
    cx: &Context<'_>,
    state: &[Val],
    (pc, instruction): At,
    out: &mut crate::aot::residual::kinds::Out,
    function: u32,
    arguments: &[Val],
    plain: bool,
) -> Result<Val, String> {
    let function = cx.bodies.callee(cx.function, pc, function);
    crate::aot::residual::overwritten::observe(cx, pc, state, instruction, function);
    // A plain closure's call site can take a copy of it; a bound one's passes its maker's record.
    let site = plain.then_some((cx.function, pc as u32));
    let this = receiver_this(cx, state, instruction, function)?;
    out.calls.push((function, arguments.to_vec(), this, site));
    // An async function's call answers its promise, which nothing here reads (`stdin_lines::admitted`).
    if cx.program.function(cx.bodies.origin(function)).is_async {
        return Ok(Val::Top);
    }
    Ok(returns_of(cx, function))
}

/// The join of what each function of a closure set returns, after each function's call.
fn closure_set(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
    out: &mut crate::aot::residual::kinds::Out,
    functions: &[u32],
    arguments: &[Val],
) -> Result<Val, String> {
    let mut returns = Val::Unset;
    for function in functions.iter().copied() {
        let this = receiver_this(cx, state, instruction, function)?;
        out.calls.push((function, arguments.to_vec(), this, None));
        returns = returns.join(&returns_of(cx, function));
    }
    Ok(returns)
}

/// The call of `function` with the first argument as its `this` and the rest as its arguments.
fn invoke(
    cx: &Context<'_>,
    pc: usize,
    out: &mut crate::aot::residual::kinds::Out,
    function: u32,
    arguments: &[Val],
) -> Result<Val, String> {
    let function = cx.bodies.callee(cx.function, pc, function);
    let (receiver, rest) = match arguments.split_first() {
        Some((receiver, rest)) => (*receiver, rest.to_vec()),
        None => (Val::Undefined, Vec::new()),
    };
    let this = if reads_this(cx, function) {
        receiver
    } else {
        Val::Undefined
    };
    out.calls
        .push((function, rest, this, Some((cx.function, pc as u32))));
    Ok(returns_of(cx, function))
}

/// The `this` a call of `function` passes: its receiver register where the function reads `this`, else `undefined`.
fn receiver_this(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
    function: u32,
) -> Result<Val, String> {
    if reads_this(cx, function) {
        register(state, instruction.register_c())
    } else {
        Ok(Val::Undefined)
    }
}

/// What a call of `function` answers: the function's known returns, or `Unset` where none is known yet.
fn returns_of(cx: &Context<'_>, function: u32) -> Val {
    cx.functions
        .get(function as usize)
        .and_then(Option::as_ref)
        .map_or(Val::Unset, |known| known.returns)
}

/// A call of a text method: `charCodeAt`, `fromCharCode`, `charAt`, `substring`, `toString` and `substr`. `None` for
/// any other callee.
fn text_call(
    cx: &Context<'_>,
    state: &[Val],
    (pc, instruction): At,
    callee: &Val,
    arguments: &[Val],
) -> Result<Option<Val>, String> {
    Ok(Some(match callee {
        Val::CharCodeAt => char_code_at(cx, state, (pc, instruction), arguments)?,
        Val::FromCharCode => from_char_code(arguments)?,
        Val::CharAt => char_at(state, instruction, arguments)?,
        Val::Substring(cut) => substring(cut, state, instruction, arguments)?,
        Val::OwnString => own_string(state, instruction, arguments)?,
        Val::Substr => substr(state, instruction, arguments)?,
        _ => return Ok(None),
    }))
}

/// `text.charCodeAt(index)` of a text and an index the build holds: the code unit there, Static.
fn char_code_at(
    cx: &Context<'_>,
    state: &[Val],
    (pc, instruction): At,
    arguments: &[Val],
) -> Result<Val, String> {
    match (
        register(state, instruction.register_c())?,
        arguments.first(),
    ) {
        (Val::Unset, _) | (_, Some(Val::Unset)) => Ok(Val::Unset),
        (Val::Text(text), index) => text_unit(&text.get(), index),
        // A line's unit at an index a comparison proved below its length (`stdin_lines::LINE_SITE`).
        (Val::Line, Some(Val::Below(bound, _)))
            if *bound
                == (Bound {
                    site: crate::aot::residual::stdin_lines::LINE_SITE,
                    holder: holder(cx, pc, instruction.register_c()),
                }) =>
        {
            Ok(Val::Int(crate::aot::residual::stdin_lines::UNITS))
        }
        // A run-time string's unit at an int32 index (or a Number's exact one), which the read checks lies within
        // it, ASCII (`string_field`).
        (Val::Str, Some(index)) if narrows_to_int32(index) => Ok(Val::Int(
            IntRange::bounds(0, i64::from(crate::aot::residual::text_units::ASCII_MAX))
                .ok_or("no ASCII range")?,
        )),
        (receiver, _) => Err(format!("charCodeAt of {receiver:?}")),
    }
}

/// `String.fromCharCode(unit)` of one int32 its range proves ASCII, or of one number or int32-or-absent value
/// where the run has an exact fallback: the one-unit string of an ASCII unit, which the call checks it is unless
/// the range proved it (`Emitter::unit_string`).
fn from_char_code(arguments: &[Val]) -> Result<Val, String> {
    match arguments {
        [Val::Unset] => Ok(Val::Unset),
        [unit] if crate::aot::residual::text_units::ascii_unit_kind(unit) => Ok(Val::Str),
        [unit]
            if (narrows_to_int32(unit) || matches!(unit, Val::Optional(..)))
                && crate::aot::residual::heap::assume() =>
        {
            Ok(Val::Str)
        }
        arguments => Err(format!("fromCharCode of {arguments:?}")),
    }
}

/// `charAt(index)` of a text or a run-time string at an int32 index.
fn char_at(state: &[Val], instruction: WideInstruction, arguments: &[Val]) -> Result<Val, String> {
    match (
        register(state, instruction.register_c())?,
        arguments.first(),
    ) {
        (Val::Unset, _) | (_, Some(Val::Unset)) => Ok(Val::Unset),
        (Val::Text(text), index) => text_char(&text.get(), index),
        (Val::Str, Some(index)) if narrows_to_int32(index) => Ok(Val::Str),
        (receiver, _) => Err(format!("charAt of {receiver:?}")),
    }
}

/// `substring` of a run-time string between one or two int32-narrowed bounds (`Emitter::string_slice`).
fn substring(
    cut: &Cut,
    state: &[Val],
    instruction: WideInstruction,
    arguments: &[Val],
) -> Result<Val, String> {
    match (register(state, instruction.register_c())?, arguments) {
        (Val::Unset, _) => Ok(Val::Unset),
        (_, bounds) if bounds.contains(&Val::Unset) => Ok(Val::Unset),
        (Val::Str, [start, end @ ..]) if cuts_alike(*cut, start, end) => Ok(Val::Str),
        (receiver, bounds) => Err(format!("{cut:?} of {receiver:?} at {bounds:?}")),
    }
}

/// `toString()` of a run-time string, which answers the string.
fn own_string(
    state: &[Val],
    instruction: WideInstruction,
    arguments: &[Val],
) -> Result<Val, String> {
    match (register(state, instruction.register_c())?, arguments) {
        (Val::Unset, _) => Ok(Val::Unset),
        (Val::Str, []) => Ok(Val::Str),
        (receiver, arguments) => Err(format!("toString of {receiver:?} with {arguments:?}")),
    }
}

/// `substr(start)` of an edge row's ASCII string from a Static start at least 0: the bytes past it.
fn substr(state: &[Val], instruction: WideInstruction, arguments: &[Val]) -> Result<Val, String> {
    match (register(state, instruction.register_c())?, arguments) {
        (Val::Unset, _) | (_, [Val::Unset]) => Ok(Val::Unset),
        (Val::Bytes, [Val::Int(start)]) if start.min == start.max && start.min >= 0 => {
            Ok(Val::Bytes)
        }
        (receiver, arguments) => Err(format!("substr of {receiver:?} at {arguments:?}")),
    }
}

/// A call of a constructor, a builtin of the global object, a Number method, or a host row. `None` for any other
/// callee.
fn builtin_call(
    cx: &Context<'_>,
    state: &[Val],
    (pc, instruction): At,
    callee: &Val,
    arguments: &[Val],
) -> Result<Option<Val>, String> {
    Ok(Some(match callee {
        Val::Constructor(intrinsic) if crate::aot::residual::heap::ERRORS.contains(intrinsic) => {
            crate::aot::residual::heap::failure(state, instruction.call_window())?
        }
        // `String(value)` of a primitive is its text: the value as a concatenation's one part (`pieces_of`).
        Val::Constructor(Intrinsic::String) => match arguments.first() {
            None => Val::Text("".into()),
            Some(Val::Unset) => Val::Unset,
            Some(value) => Val::Concat(pieces_of(pc, 0, *value)?.into()),
        },
        // A method of `Number.prototype` formats its Number receiver at the digits its argument names, which a range
        // proves in the method's domain: a text an edge row writes.
        Val::NumberMethod(index) => {
            number_method_call(state, instruction, usize::from(*index), arguments)?
        }
        // A builtin of the global object answers from its argument kinds (`builtins::call`).
        Val::Builtin(native) => crate::aot::residual::builtins::call(
            *native,
            &register(state, instruction.register_c())?,
            arguments,
        )?,
        Val::HostFunction(function) => {
            crate::aot::residual::builtins::host_call(cx.program, *function, arguments)?
        }
        _ => return Ok(None),
    }))
}

/// A call of a `Number.prototype` method: its receiver formatted at digits the method's domain admits.
fn number_method_call(
    state: &[Val],
    instruction: WideInstruction,
    index: usize,
    arguments: &[Val],
) -> Result<Val, String> {
    let receiver = register(state, instruction.register_c())?;
    let (_, _, least, most, absent) = NUMBER_METHODS[index];
    match (receiver, arguments.first()) {
        (Val::Unset, _) | (_, Some(Val::Unset)) => Ok(Val::Unset),
        (receiver, Some(Val::Int(digits)))
            if receiver.rank().is_some() && digits.min >= least && digits.max <= most =>
        {
            Ok(Val::Bytes)
        }
        (receiver, None | Some(Val::Undefined))
            if receiver.rank().is_some() && absent.is_some() =>
        {
            Ok(Val::Bytes)
        }
        (receiver, digits) => Err(format!(
            "a Number method of {receiver:?} at digits {digits:?}"
        )),
    }
}

/// A call of a function of `Math`, a push or a pop of an array, a join of an array, or a call of `undefined`. `None`
/// for any other callee.
fn heap_call(
    cx: &Context<'_>,
    arguments: &[Val],
    out: &mut crate::aot::residual::kinds::Out,
    callee: &Val,
) -> Result<Option<Val>, String> {
    Ok(Some(match callee {
        // A function of `Math` reads the Numbers of its arguments (`to_number`) and answers one.
        Val::MathFunction(_) => {
            for argument in arguments {
                to_number(cx, argument, &mut out.calls)?;
            }
            Val::Number
        }
        Val::Push(site) => push(cx, *site, arguments, out)?,
        Val::Pop(site) => pop(cx, *site, out)?,
        Val::Join(site) => join(cx, *site, arguments)?,
        Val::Unset => Val::Unset,
        _ => return Ok(None),
    }))
}

/// A push appends one value the array's words hold (a number or a pointer) to an array literal of no elements, and
/// answers its new length.
fn push(
    cx: &Context<'_>,
    site: (u32, u32),
    arguments: &[Val],
    out: &mut crate::aot::residual::kinds::Out,
) -> Result<Val, String> {
    let [value] = arguments else {
        return Err("a push of other than one value".into());
    };
    if cx.facts.element(site, 0).is_some() {
        return Err("a push to an array literal with elements".into());
    }
    // A number that may be absent is pushed as the word that keeps `undefined` and `null` apart
    // (`Emitter::pushed_word`).
    out.facts
        .push(site, &crate::aot::residual::heap::pushed_kind(value)?);
    Ok(Val::Int(
        IntRange::bounds(1, IntRange::FULL.max).unwrap_or(IntRange::FULL),
    ))
}

/// A pop removes a growing array's last value, a pointer or an int32-or-absent word, and answers it, or `undefined`
/// where none is left.
fn pop(
    cx: &Context<'_>,
    site: (u32, u32),
    out: &mut crate::aot::residual::kinds::Out,
) -> Result<Val, String> {
    if !out.facts.popped.contains(&site) {
        out.facts.popped.push(site);
    }
    match cx.facts.grown(site) {
        None => Ok(Val::Unset),
        Some(values)
            if (values.is_pointer() && !values.string())
                || matches!(
                    values.held_rank(),
                    Some(RANK_INT32 | crate::aot::residual::kinds::RANK_OPTIONAL)
                ) =>
        {
            Ok(values.join(&Val::Undefined))
        }
        Some(values) => Err(format!("a pop of values of {values:?}")),
    }
}

/// A join of an array of strings with a Static separator (`,` where none is passed): one string.
fn join(cx: &Context<'_>, site: (u32, u32), arguments: &[Val]) -> Result<Val, String> {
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
