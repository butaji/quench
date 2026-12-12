//! The constructions of the heap: a construction of a known closure, an intrinsic constructor's record, an object
//! literal's object, and the errors the residual builds.
use super::super::kinds::{Call, Context, Intrinsic, Val, register};
use super::arrays::sized_holes;
use super::*;
use quench_runtime::bytecode::{ConstructArguments, RegisterWindow, WideInstruction};

/// The object a construction of a known closure builds; the construction calls the closure
/// with the object as its `this`.
pub(in crate::aot::residual) fn construct(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    instruction: WideInstruction,
    (calls, facts): (&mut Vec<Call>, &mut Facts),
) -> Result<Val, String> {
    let ConstructArguments::Registers(window) = instruction.construct_arguments() else {
        return Err("a construction with spread arguments".into());
    };
    let (class, site) = match register(state, instruction.register_b())? {
        // A plain closure's construction site can take a copy of its constructor, as its call site can (`ops::call`).
        Val::Closure(class) => (class, Some((cx.function, pc as u32))),
        Val::Bound(class) => (class, None),
        callee => return construct_intrinsic(cx, (pc, state), window, callee, facts),
    };
    let arguments = (0..window.count)
        .map(|at| register(state, window.base + at))
        .collect::<Result<Vec<_>, _>>()?;
    // The object is the class of the copy that runs (`Bodies::callee`): each copy's stores make its own layout.
    let body = cx.bodies.callee(cx.function, pc, class);
    // A constructor that returns an object makes that object the construction's value, not its `this`.
    if !cx.functions.get(body as usize).and_then(Option::as_ref).is_none_or(|known| known.returns.holds_no_object()) {
        return Err("a constructor that returns an object".into());
    }
    seed_defaults(facts, cx.bodies.origin(body), body);
    // A construction whose constructor's body follows it unfolded only allocates (`Bodies::allocates_only`).
    if !cx.bodies.allocates_only(cx.function, pc) {
        calls.push((body, arguments, Val::Object(body), site));
    }
    Ok(Val::Object(body))
}

/// The value a construction of `callee` makes where no closure does: an intrinsic constructor's record, an error's, or
/// `Unset` where no round has solved the constructor yet (its object follows in a later round).
fn construct_intrinsic(
    cx: &Context<'_>,
    (pc, state): (usize, &[Val]),
    window: RegisterWindow,
    callee: Val,
    facts: &mut Facts,
) -> Result<Val, String> {
    match callee {
        // `new Date()`: a Date of the time the clock edge reads (`lower::Edge::TimeValue`).
        Val::Constructor(Intrinsic::Date) if window.count == 0 => Ok(Val::Date),
        // `new Array()` and `new Object()` are the literals `[]` and `{}` of the construction's site.
        Val::Constructor(Intrinsic::Array) if window.count == 0 => {
            Ok(Val::Array(cx.function, pc as u32))
        }
        Val::Constructor(Intrinsic::Array) if window.count == 1 => {
            sized_array(cx, (pc, state), window, facts)
        }
        Val::Constructor(intrinsic) if ERRORS.contains(&intrinsic) => failure(state, window),
        Val::Constructor(Intrinsic::Object) if window.count == 0 => cx
            .bodies
            .literal_class(cx.function, pc)
            .map(Val::Object)
            .ok_or_else(|| "an object construction at no site".into()),
        // A constructor no round has solved yet: its object follows in a later round.
        Val::Unset => Ok(Val::Unset),
        callee => Err(format!("a construction of {callee:?}")),
    }
}

/// `new Array(n)`: of an int32 `n` the build knows, a literal of `n` holes, each `undefined` until a store fills it: a
/// fixed count of words, as `[,,]`'s. An `n` the build bounds but does not know is a growing array of n holes, whose
/// record takes n at run time (`heap_emit::construct`); one that may be negative checks it is not, the run restarting
/// as the engine's where it is (whose RangeError it raises). A Number n is checked an int32 as well
/// (`Emitter::constructed_length`).
fn sized_array(
    cx: &Context<'_>,
    (pc, state): (usize, &[Val]),
    window: RegisterWindow,
    facts: &mut Facts,
) -> Result<Val, String> {
    let site = (cx.function, pc as u32);
    match register(state, window.base)? {
        Val::Int(range) if range.min == range.max && range.min >= 0 => {
            sized_holes(facts, site, range.min as usize)
        }
        Val::Int(range) if range.min >= 0 || facts.run.assume() => {
            facts.push(site, &Val::Undefined)
        }
        Val::Number | Val::Real(..) | Val::Integer(_) if facts.run.assume() => {
            facts.push(site, &Val::Undefined)
        }
        Val::Unset => return Ok(Val::Unset),
        other => return Err(format!("new Array of {other:?}")),
    }
    Ok(Val::Array(site.0, site.1))
}

/// The error constructors whose record the residual builds (`Emitter::failure`).
pub(in crate::aot::residual) const ERRORS: [Intrinsic; 3] = [
    Intrinsic::Error,
    Intrinsic::TypeError,
    Intrinsic::RangeError,
];

/// `new Error(message)`, and `Error(message)`, which constructs as `new` does (ECMA-262 §20.5.1.1): an error record
/// whose message is the message's text (`Emitter::failure`).
pub(in crate::aot::residual) fn failure(
    state: &[Val],
    window: RegisterWindow,
) -> Result<Val, String> {
    match (window.count, register(state, window.base)) {
        (0, _) => Ok(Val::Failure),
        (1, Ok(Val::Unset)) => Ok(Val::Unset),
        (1, Ok(message)) if super::super::ops::printable(&message).is_ok() => Ok(Val::Failure),
        (_, message) => Err(format!("an error of the message {message:?}")),
    }
}

/// A copy's object starts with the fields its prototype holds `null` for, as its original's do (`Facts::defaults`).
fn seed_defaults(facts: &mut Facts, origin: usize, copy: u32) {
    if origin == copy as usize {
        return;
    }
    let atoms = facts.defaults.get(origin).cloned().unwrap_or_default();
    for atom in atoms {
        facts.store_field(copy, atom, &Val::Null);
    }
}

/// The shape site and value registers of an object literal of keys (`{a: x, b: y}`), in key order.
pub(in crate::aot::residual) fn object_literal(
    instruction: WideInstruction,
) -> Option<(usize, Vec<u16>)> {
    match quench_runtime::staged::Allocation::decode(instruction, &[])?.1 {
        quench_runtime::staged::Allocation::ObjectPair {
            site,
            first,
            second,
        } => Some((site as usize, vec![first, second])),
        quench_runtime::staged::Allocation::ObjectLiteral { site, window } => Some((
            site as usize,
            (0..window.count).map(|at| window.base + at).collect(),
        )),
        _ => None,
    }
}

/// An object literal of keys: an object of its site's class (`Bodies::literal_class`), each key a field its
/// value joins, as a construction's stores would, but a default a callee overwrites first (`Bodies::overwritten`).
pub(in crate::aot::residual) fn define_literal(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<Val, String> {
    let (site, values) = object_literal(instruction).ok_or("no object literal")?;
    let atoms = cx
        .program
        .object_site_atoms(site)
        .ok_or("an object literal of no shape")?;
    let class = cx
        .bodies
        .literal_class(cx.function, pc)
        .ok_or("an object literal at no site")?;
    for (atom, value) in atoms
        .iter()
        .zip(&values)
        .filter(|(atom, _)| !cx.bodies.overwritten(cx.function, site, **atom))
    {
        let value = register(state, *value)?;
        if matches!(value, Val::Method(_)) {
            return Err("a literal of a union's method".into());
        }
        facts.store_field(class, *atom, &value);
    }
    Ok(Val::Object(class))
}
