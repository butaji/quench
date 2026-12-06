//! Field reads: a property of a host object, a closure, a prototype, an intrinsic constructor or `Math`, and the
//! holder a read's base is held in (`holder`).
use super::*;

/// A method a constructor's `this` reads before anything may write it (`Bodies::reads_fresh_this`): the object a
/// construction just made holds no own field, so the read is its prototype chain's closure, Static. Only where every
/// call constructs (`FunctionKinds::plain`), so `this` is that new object.
fn fresh_method(cx: &Context<'_>, pc: usize, base: &Val, atom: u32) -> Option<Val> {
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
pub(super) fn field(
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
    let base = field_base(cx, state, base)?;
    if let Some(method) = fresh_method(cx, pc, &base, atom) {
        return Ok(method);
    }
    if base.is_pointer() || base == Val::Undefined {
        return super::heap::load_field(cx, &base, atom);
    }
    if let Some(value) = super::stdin_lines::field(&base, cx.program.atoms.get(atom as usize))? {
        return Ok(value);
    }
    field_of(cx, base, atom)
}

/// The value a field read's base holds: its register's, `this`, or a local's past the registers (a local read fused
/// into the lookup).
fn field_base(
    cx: &Context<'_>,
    state: &[Val],
    base: quench_runtime::bytecode::FieldBase,
) -> Result<Val, String> {
    match base.register_index() {
        Some(register) => super::kinds::register(state, register),
        None if base == quench_runtime::bytecode::FieldBase::THIS => Ok(cx.this.clone()),
        None => match base.local_index() {
            Some(slot) => state
                .get(cx.registers + usize::from(slot))
                .cloned()
                .ok_or_else(|| "a local past the frame".into()),
            None => Err("a field of no register".into()),
        },
    }
}

/// The kind a field `atom` of the base `base` reads, by the base's kind: a closure's, a prototype's method, an
/// intrinsic's or `Math`'s stored field, or a host object's.
fn field_of(cx: &Context<'_>, base: Val, atom: u32) -> Result<Val, String> {
    let name = cx.program.atoms.get(atom as usize);
    Ok(match base {
        Val::Closure(function) => closure_field(cx, function, name, atom),
        Val::Prototype(class) => cx.facts.method(class, atom).cloned().unwrap_or(Val::Unset),
        base @ Val::Constructor(_) => constructor_field(cx, &base, name, atom),
        Val::Math => math_field(cx, name, atom),
        Val::Unset => Val::Unset,
        base => return field_host(base, name),
    })
}

/// A closure's field: its prototype, else its own static field (`heap::Facts::static_field`), else `call` or `apply`
/// of `Function.prototype`, else a method the program stored on `Object.prototype`; nothing before any store.
fn closure_field(cx: &Context<'_>, function: u32, name: Option<&str>, atom: u32) -> Val {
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

/// A field of an intrinsic constructor: `Object.prototype`, else the field the program stored on it (`record`),
/// nothing before its store.
fn constructor_field(cx: &Context<'_>, base: &Val, name: Option<&str>, atom: u32) -> Val {
    if matches!(base, Val::Constructor(Intrinsic::Object)) && name == Some("prototype") {
        return Val::Prototype(cx.facts.object_prototype());
    }
    cx.facts
        .record(base)
        .and_then(|record| cx.facts.static_field(record, atom))
        .map_or(Val::Unset, |(_, kind)| kind.clone())
}

/// A field of `Math`: the one the program stored, else the intrinsic function of that name (`math_intrinsic`).
fn math_field(cx: &Context<'_>, name: Option<&str>, atom: u32) -> Val {
    match cx
        .facts
        .record(&Val::Math)
        .and_then(|record| cx.facts.static_field(record, atom))
    {
        Some((_, kind)) => kind.clone(),
        None => name.and_then(math_intrinsic).unwrap_or(Val::Unset),
    }
}

/// A field of a host object, a text or a byte string the build holds, else a method of a Number's prototype.
fn field_host(base: Val, name: Option<&str>) -> Result<Val, String> {
    if let Some(value) = host_field(&base, name).or_else(|| text_field(&base, name)) {
        return Ok(value);
    }
    match name {
        // A method of `Number.prototype` read from a Number (no program writes the intrinsic prototype).
        Some(name) if base.rank().is_some() && number_method(name).is_some() => {
            Ok(number_method(name).map_or(Val::Unset, |index| Val::NumberMethod(index as u8)))
        }
        _ => Err(format!("the field {name:?} of {base:?}")),
    }
}

/// The field a host object of the build holds: `process.argv`, its length, `console.log`, and `bind` of it.
fn host_field(base: &Val, name: Option<&str>) -> Option<Val> {
    match (base, property(name)) {
        (Val::Process, Some(Property::Argv)) => Some(Val::Argv),
        (Val::Argv, _) if name == Some("length") => Some(Val::Int(
            IntRange::bounds(0, IntRange::FULL.max).unwrap_or(IntRange::FULL),
        )),
        (Val::Console, Some(Property::Log)) => Some(Val::Log),
        (Val::Log, Some(Property::Bind)) => Some(Val::LogBind),
        _ => None,
    }
}

/// The field of a text the build holds (its length in UTF-16 code units, Static, and its methods), or of a byte string.
fn text_field(base: &Val, name: Option<&str>) -> Option<Val> {
    match (base, property(name)) {
        (Val::Text(text), _) if name == Some("length") => Some(Val::Int(IntRange::singleton(
            text.get().encode_utf16().count() as i64,
        ))),
        (Val::Text(_), Some(Property::CharCodeAt)) => Some(Val::CharCodeAt),
        (Val::Text(_), Some(Property::CharAt)) => Some(Val::CharAt),
        (Val::Bytes, Some(Property::Substr)) => Some(Val::Substr),
        _ => None,
    }
}

/// A field read's `value`, a `Length` holding to the frame slot its base came from (`holder`).
pub(in crate::aot::residual) fn held(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    value: Val,
) -> Val {
    let base = match instruction.field_lookup() {
        Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) => base.register_index(),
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
pub(in crate::aot::residual) fn holder(cx: &Context<'_>, pc: usize, register: u16) -> u16 {
    let slot = loaded_local(cx, pc, register)
        .or_else(|| super::paths::first_read(cx, pc, register).map(usize::from))
        .unwrap_or(usize::from(register));
    u16::try_from(slot)
        .ok()
        .filter(|slot| *slot != super::kinds::UNHELD)
        .unwrap_or(super::kinds::UNHELD)
}
