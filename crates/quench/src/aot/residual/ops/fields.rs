//! The value of a field read, by the kind of its base.
use super::homes::holder;
use super::math::{math_intrinsic, number_method};
use super::*;

/// The host object or number a field read names.
pub(super) fn field(
    cx: &Context<'_>,
    instruction: WideInstruction,
    state: &[Val],
) -> Result<Val, String> {
    let Some(quench_runtime::bytecode::FieldLookup::Atom { atom, base, .. }) =
        instruction.field_lookup()
    else {
        return Err("a field read by site".into());
    };
    let base = field_base(cx, state, base)?;
    if base.is_pointer() || base == Val::Undefined {
        return heap::load_field(cx, &base, atom);
    }
    let name = cx.program.atoms.get(atom as usize);
    if let Some(value) = stdin_lines::field(&base, name)? {
        return Ok(value);
    }
    field_of(cx, &base, atom, name)
}

/// The value of a field read's base: its register, `this`, or the frame's local it was fused with (past its registers).
fn field_base(
    cx: &Context<'_>,
    state: &[Val],
    base: quench_runtime::bytecode::FieldBase,
) -> Result<Val, String> {
    Ok(match base.register_index() {
        Some(register) => kinds::register(state, register)?,
        None if base == quench_runtime::bytecode::FieldBase::THIS => cx.this.clone(),
        None => match base.local_index() {
            Some(slot) => state
                .get(cx.registers + usize::from(slot))
                .cloned()
                .ok_or("a local past the frame")?,
            None => return Err("a field of no register".into()),
        },
    })
}

/// The value of a field read off a base the field table decides: a closure's, a prototype's, `Math`'s, an intrinsic
/// constructor's, or a host or text field (`plain_field`).
fn field_of(cx: &Context<'_>, base: &Val, atom: u32, name: Option<&str>) -> Result<Val, String> {
    Ok(match base {
        Val::Closure(function) => closure_field(cx, *function, atom, name),
        // A method read off a prototype (`C.prototype.m`, a super call's method): the closure its chain holds, Static.
        Val::Prototype(class) => cx.facts.method(*class, atom).cloned().unwrap_or(Val::Unset),
        Val::Math => math_field(cx, atom, name),
        Val::Constructor(_) => constructor_field(cx, base, atom, name),
        // A base no round has solved yet (an element before its definitions are joined).
        Val::Unset => Val::Unset,
        _ => plain_field(base, name).ok_or_else(|| format!("the field {name:?} of {base:?}"))?,
    })
}

/// A closure's field: its prototype (its own, or the class's whose prototype replaced it, `heap::Facts::prototype`); else
/// its own field, the kind its stores joined (`heap::Facts::statics`); else `call` or `apply` of `Function.prototype`, which
/// no program writes; else a method the program stored on `Object.prototype`, the next link of `Function.prototype`'s chain.
fn closure_field(cx: &Context<'_>, function: u32, atom: u32, name: Option<&str>) -> Val {
    if name == Some("prototype") {
        return Val::Prototype(cx.facts.prototype(function));
    }
    match cx.facts.static_field(function, atom) {
        Some((_, kind)) => kind.clone(),
        None if name == Some("call") => Val::Invoke(function),
        None if name == Some("apply") => Val::Apply(function),
        None => cx
            .facts
            .method(cx.facts.object_prototype(), atom)
            .cloned()
            .unwrap_or(Val::Unset),
    }
}

/// A field of `Math`: one the program stored on it, else the intrinsic function or constant of that name. Nothing before a
/// store is joined; an intrinsic no store writes (`Math.floor`) has no place, so its read declines where it is emitted
/// (`Emitter::static_place`).
fn math_field(cx: &Context<'_>, atom: u32, name: Option<&str>) -> Val {
    match cx
        .facts
        .record(&Val::Math)
        .and_then(|record| cx.facts.static_field(record, atom))
    {
        Some((_, kind)) => kind.clone(),
        None => name.and_then(math_intrinsic).unwrap_or(Val::Unset),
    }
}

/// A field of an intrinsic constructor: `Object.prototype`, or a field the program stored on it (`Object.extend`), where
/// nothing before the store is joined.
fn constructor_field(cx: &Context<'_>, base: &Val, atom: u32, name: Option<&str>) -> Val {
    match (base, name) {
        (Val::Constructor(Intrinsic::Object), Some("prototype")) => {
            Val::Prototype(cx.facts.object_prototype())
        }
        _ => cx
            .facts
            .record(base)
            .and_then(|record| cx.facts.static_field(record, atom))
            .map_or(Val::Unset, |(_, kind)| kind.clone()),
    }
}

/// A field the table decides by its base's kind: a text's `length` and `charCodeAt`, `process.argv`, the length of its
/// argument list, `console.log`, and a method of `Number.prototype` read from a Number.
fn plain_field(base: &Val, name: Option<&str>) -> Option<Val> {
    Some(match (base, name) {
        (Val::Text(text), Some("length")) => {
            Val::Int(IntRange::singleton(text.encode_utf16().count() as i64))
        }
        (Val::Text(_), Some("charCodeAt")) => Val::CharCodeAt,
        (Val::Process, Some("argv")) => Val::Argv,
        (Val::Argv, Some("length")) => {
            Val::Int(IntRange::bounds(0, IntRange::FULL.max).unwrap_or(IntRange::FULL))
        }
        (Val::Console, Some("log")) => Val::Log,
        // A method of `Number.prototype` read from a Number (no program writes the intrinsic prototype).
        (base, Some(name)) if base.rank().is_some() => {
            Val::NumberMethod(number_method(name)? as u8)
        }
        _ => return None,
    })
}

/// A field read's `value`, a `Length` holding to the frame slot its base came from (`holder`).
pub(super) fn held(cx: &Context<'_>, pc: usize, instruction: WideInstruction, value: Val) -> Val {
    let base = match instruction.field_lookup() {
        Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) => base.register_index(),
        _ => None,
    };
    match (value, base) {
        (Val::Length(bound), Some(base)) => Val::Length(kinds::Bound {
            holder: holder(cx, pc, base),
            ..bound
        }),
        (value, _) => value,
    }
}
