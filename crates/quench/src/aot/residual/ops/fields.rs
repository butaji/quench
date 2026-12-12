//! Field reads of the residual compiler: a base's own fields, the methods of primitives and strings, and the
//! values a read answers from the kinds.
use super::*;

/// A method a constructor's `this` reads before anything may write it (`Bodies::reads_fresh_this`): the object a
/// construction just made holds no own field, so the read is its prototype chain's closure, Static. Only where every
/// call constructs (`FunctionKinds::plain`), so `this` is that new object.
pub(in crate::aot::residual) fn fresh_method(
    cx: &Context<'_>,
    pc: usize,
    base: &Val,
    atom: u32,
) -> Option<Val> {
    let Val::Object(class) = base else {
        return None;
    };
    let constructed = cx
        .functions
        .get(cx.function as usize)?
        .as_ref()
        .is_some_and(|known| !known.plain);
    if !constructed || !cx.bodies.reads_fresh_this(cx.function, pc) {
        return None;
    }
    cx.facts
        .inherited(*class, atom)
        .filter(|kind| matches!(kind, Val::Closure(_)))
        .cloned()
}

/// The host object or number a field read names.
pub(in crate::aot::residual) fn field(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    state: &[Val],
) -> Result<Val, String> {
    let Some(quench_runtime::bytecode::FieldLookup::Atom { atom, base, .. }) =
        instruction.field_lookup()
    else {
        return Err("a field read by site".into());
    };
    let base = super::super::unread::read_base((cx.this, cx.registers), state, base)?;
    if let Some(value) = primitive_field(cx, pc, &base, atom)? {
        return Ok(value);
    }
    if base.is_pointer() || base == Val::Undefined {
        return super::super::heap::load_field(cx, &base, atom);
    }
    if let Some(value) =
        super::super::stdin_lines::field(&base, cx.program.atoms.get(atom as usize))?
    {
        return Ok(value);
    }
    member_field(cx, &base, atom)
}

/// A field a primitive base or a string answers from its chain: a fresh or string method, a string's field or probe,
/// a regular expression's method, or `undefined` where neither the engine nor the program put it on the chain.
fn primitive_field(
    cx: &Context<'_>,
    pc: usize,
    base: &Val,
    atom: u32,
) -> Result<Option<Val>, String> {
    if let Some(method) = fresh_method(cx, pc, base, atom) {
        return Ok(Some(method));
    }
    if let Some(method) = string_method(cx, base, atom) {
        return Ok(Some(method));
    }
    if let Some(value) = string_field(base, cx.program.atoms.get(atom as usize)) {
        return Ok(Some(value));
    }
    let name = cx.program.atoms.get(atom as usize);
    if let Some(value) = name.and_then(|name| super::super::regexp::method(base, name)) {
        return Ok(Some(value));
    }
    if let Some(probe) = string_probe(cx, base, atom) {
        return Ok(Some(probe));
    }
    if absent_from_primitive(cx, base, atom) {
        return Ok(Some(Val::Undefined));
    }
    Ok(None)
}

/// The field of a base the program or the engine holds an object for: a closure's, a prototype's, an intrinsic's, or
/// `Math`'s. Any other base answers from `value_field`.
fn member_field(cx: &Context<'_>, base: &Val, atom: u32) -> Result<Val, String> {
    let name = cx.program.atoms.get(atom as usize);
    match base {
        Val::Closure(function) => Ok(closure_field(cx, *function, atom, name)),
        // A method read off a prototype (`C.prototype.m`, a super call's method): the closure its chain holds, Static.
        Val::Prototype(class) => Ok(cx.facts.method(*class, atom).cloned().unwrap_or(Val::Unset)),
        Val::Constructor(intrinsic) => constructor_field(cx, base, *intrinsic, atom, name),
        // A field the program stored on `Math`, nothing before its store is joined; an intrinsic no store writes
        // (`Math.floor`) has no place, so its read declines where it is emitted (`Emitter::static_place`).
        Val::Math => Ok(
            match cx
                .facts
                .record(&Val::Math)
                .and_then(|record| cx.facts.static_field(record, atom))
            {
                Some((_, kind)) => *kind,
                None => name.and_then(math_intrinsic).unwrap_or(Val::Unset),
            },
        ),
        // A base no round has solved yet (an element before its definitions are joined).
        Val::Unset => Ok(Val::Unset),
        _ => value_field(base, name),
    }
}

/// A closure's field: its prototype, or the kind its stores joined (`heap::Facts::statics`); else `call` or `apply`
/// of `Function.prototype`, which no program writes; else a method the program stored on `Object.prototype` (the next
/// link of `Function.prototype`'s chain); nothing before any store.
fn closure_field(cx: &Context<'_>, function: u32, atom: u32, name: Option<&str>) -> Val {
    // A closure's prototype: its own, or the class's whose prototype replaced it (`heap::Facts::prototype`).
    if name == Some("prototype") {
        return Val::Prototype(cx.facts.prototype(function));
    }
    match cx.facts.static_field(function, atom) {
        Some((_, kind)) => *kind,
        None if name == Some("call") => Val::Invoke(function),
        None if name == Some("apply") => Val::Apply(function),
        None => cx
            .facts
            .method(cx.facts.object_prototype(), atom)
            .cloned()
            .unwrap_or(Val::Unset),
    }
}

/// An intrinsic constructor's field: its prototype, or a field the program stored on it, nothing before its store
/// being joined; `String.fromCharCode` and the Date statics are the intrinsic's own.
fn constructor_field(
    cx: &Context<'_>,
    base: &Val,
    intrinsic: Intrinsic,
    atom: u32,
    name: Option<&str>,
) -> Result<Val, String> {
    match (intrinsic, name) {
        // `Object.prototype`: the prototype past every class's, which holds the methods the program stores there.
        (Intrinsic::Object, Some("prototype")) => Ok(Val::Prototype(cx.facts.object_prototype())),
        // `Array.prototype` or `String.prototype`, which holds the methods the program stores there.
        (intrinsic, Some("prototype"))
            if let Some(prototype) = cx.facts.intrinsic_prototype(intrinsic) =>
        {
            Ok(Val::Prototype(prototype))
        }
        _ => match cx
            .facts
            .record(base)
            .and_then(|record| cx.facts.static_field(record, atom))
        {
            Some((_, kind)) => Ok(*kind),
            None => constructor_fallback(intrinsic, name),
        },
    }
}

/// What an intrinsic constructor's field is where the program stored none: `String.fromCharCode`, a Date static, or
/// nothing yet.
fn constructor_fallback(intrinsic: Intrinsic, name: Option<&str>) -> Result<Val, String> {
    if intrinsic == Intrinsic::String && name == Some("fromCharCode") {
        Ok(Val::FromCharCode)
    } else if intrinsic == Intrinsic::Date {
        match name.and_then(builtins::date_static) {
            Some(kind) => Ok(kind),
            None => Err(format!("the Date static {name:?}")),
        }
    } else {
        Ok(Val::Unset)
    }
}

/// The field of a base that is a value rather than an object: `process.argv`, `console.log`, a Date's method, a
/// Number's or a text's method, and the lengths of text and bytes.
fn value_field(base: &Val, name: Option<&str>) -> Result<Val, String> {
    match (base, name) {
        (Val::Text(text), Some("length")) => Ok(Val::Int(IntRange::singleton(
            text.get().encode_utf16().count() as i64,
        ))),
        (Val::Process, Some("argv")) => Ok(Val::Argv),
        (Val::Argv, Some("length")) => Ok(Val::Int(
            IntRange::bounds(0, IntRange::FULL.max).unwrap_or(IntRange::FULL),
        )),
        (Val::Console, Some("log")) => Ok(Val::Log),
        (Val::LuaGlobals, Some(name)) => lua_global(name),
        // A Date's fields are `Date.prototype`'s (no program writes a Date): the methods that read its time value.
        (Val::Date, Some(name)) => date_field(name),
        (Val::Log, Some("bind")) => Ok(Val::LogBind),
        (base, Some(name)) if let Some(kind) = number_method_field(base, name) => Ok(kind),
        _ => method_field(base, name),
    }
}

/// The method of `Date.prototype` a Date's field names, which reads its time value.
fn date_field(name: &str) -> Result<Val, String> {
    builtins::date_method(name).ok_or_else(|| format!("the Date field {name}"))
}

/// A method of `Number.prototype` read from a Number (no program writes the intrinsic prototype), or nothing where
/// `base` is not a Number or `name` is no such method.
fn number_method_field(base: &Val, name: &str) -> Option<Val> {
    if base.rank().is_none() {
        return None;
    }
    number_method(name).map(|index| Val::NumberMethod(index as u8))
}

/// A method of a text or of an edge row's bytes, read off the value.
fn method_field(base: &Val, name: Option<&str>) -> Result<Val, String> {
    match (base, name) {
        (Val::Text(_), Some("charCodeAt")) => Ok(Val::CharCodeAt),
        (Val::Text(_), Some("charAt")) => Ok(Val::CharAt),
        (Val::Bytes, Some("substr")) => Ok(Val::Substr),
        // An edge row's ASCII string: its byte count is its unit count.
        (Val::Bytes, Some("length")) => Ok(Val::Int(
            IntRange::bounds(0, IntRange::FULL.max).unwrap_or(IntRange::FULL),
        )),
        (base, name) => Err(format!("the field {name:?} of {base:?}")),
    }
}

/// Whether a field read of `atom` from `base`, a primitive (a Number, a string, or a dynamic word that holds no object
/// or array), reads `undefined`: neither the engine nor the program put the field on the primitive's chain. A dynamic
/// word may hold `null` or `undefined`, whose read throws: its read checks the word (`Emitter::non_nullish`), the run
/// restarting as the engine's where it holds either.
pub(in crate::aot::residual) fn absent_from_primitive(
    cx: &Context<'_>,
    base: &Val,
    atom: u32,
) -> bool {
    let string = cx.facts.intrinsic_prototype(Intrinsic::String);
    let chain = match base {
        base if base.primitive_word() && super::super::heap::assume() => string,
        Val::Str | Val::Text(_) => string,
        base if base.rank().is_some() => None,
        _ => return false,
    };
    let stored = [Some(cx.facts.object_prototype()), chain]
        .into_iter()
        .flatten()
        .any(|prototype| cx.facts.method(prototype, atom).is_some());
    !stored
        && cx
            .program
            .atoms
            .get(atom as usize)
            .is_some_and(quench_runtime::vm::native_rows::primitive_chain_lacks)
}

/// A field read of `atom` from `base`, a dynamic word that holds a primitive, where the program stored the field on
/// `String.prototype`: a probe of the word's tag (`Val::StringProbe`), once the read checks it holds no nullish.
pub(in crate::aot::residual) fn string_probe(
    cx: &Context<'_>,
    base: &Val,
    atom: u32,
) -> Option<Val> {
    let primitive = base.primitive_word() && super::super::heap::assume();
    match string_method(cx, &Val::Str, atom)? {
        Val::Closure(method) if primitive => Some(Val::StringProbe(method)),
        _ => None,
    }
}

/// The method the program stored on `String.prototype` as field `atom`, read from a string `base`.
pub(in crate::aot::residual) fn string_method(
    cx: &Context<'_>,
    base: &Val,
    atom: u32,
) -> Option<Val> {
    let prototype = cx.facts.intrinsic_prototype(Intrinsic::String)?;
    matches!(base, Val::Str | Val::Text(_))
        .then(|| cx.facts.method(prototype, atom).cloned())
        .flatten()
}

/// A field of a run-time string value (`Val::Str`) where the run has an exact fallback: its `length` and the
/// methods that read a unit, each of which checks the string is ASCII as it reads (`Emitter::string_length`); the
/// `length` of one that may be absent (`Val::NullishStr`), which checks it is present too.
pub(in crate::aot::residual) fn string_field(base: &Val, name: Option<&str>) -> Option<Val> {
    let value = match (base, name?) {
        (Val::Str | Val::NullishStr, "length") => {
            Val::Int(IntRange::bounds(0, IntRange::FULL.max)?)
        }
        (Val::Str, name) => match name {
            "charCodeAt" => Val::CharCodeAt,
            "charAt" => Val::CharAt,
            "substring" => Val::Substring(Cut::Substring),
            "slice" => Val::Substring(Cut::Slice),
            "toString" | "valueOf" => Val::OwnString,
            _ => return None,
        },
        _ => return None,
    };
    super::super::heap::assume().then_some(value)
}
