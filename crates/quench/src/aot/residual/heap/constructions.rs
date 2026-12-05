//! Objects and arrays a residual program constructs: `new` of a known closure or builtin constructor, the literals a
//! site builds, and the error records of `new Error`.
use super::super::kinds::{Call, Context, Intrinsic, Val, register};
use super::super::ops;
use super::facts::Facts;
use quench_runtime::bytecode::{ConstructArguments, RegisterWindow, WideInstruction};

/// The error constructors whose record the residual builds (`Emitter::failure`).
pub(in crate::aot::residual) const ERRORS: [Intrinsic; 3] = [
    Intrinsic::Error,
    Intrinsic::TypeError,
    Intrinsic::RangeError,
];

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
    // A plain closure's construction site can take a copy of its constructor, as its call site can (`ops::call`).
    let (class, site) = match register(state, instruction.register_b())? {
        Val::Closure(class) => (class, Some((cx.function, pc as u32))),
        Val::Bound(class) => (class, None),
        callee => return constructed_builtin(cx, pc, state, window, facts, &callee),
    };
    let arguments = (0..window.count)
        .map(|at| register(state, window.base + at))
        .collect::<Result<Vec<_>, _>>()?;
    // The object is the class of the copy that runs (`Bodies::callee`): each copy's stores make its own layout.
    let body = cx.bodies.callee(cx.function, pc, class);
    seed_defaults(facts, cx.bodies.origin(body), body);
    calls.push((body, arguments, Val::Object(body), site));
    Ok(Val::Object(body))
}

/// The value of a construction of the builtin constructor `callee` (not a closure): its record, or the error of a
/// construction the residual has no record of.
fn constructed_builtin(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    window: RegisterWindow,
    facts: &mut Facts,
    callee: &Val,
) -> Result<Val, String> {
    match callee {
        // `new Date()`: a Date of the time the clock edge reads (`lower::Edge::TimeValue`).
        Val::Constructor(Intrinsic::Date) if window.count == 0 => Ok(Val::Date),
        // `new Array()` and `new Object()` are the literals `[]` and `{}` of the construction's site.
        Val::Constructor(Intrinsic::Array) if window.count == 0 => {
            Ok(Val::Array(cx.function, pc as u32))
        }
        Val::Constructor(Intrinsic::Array) if window.count == 1 => {
            constructed_sized_array(cx, pc, state, window, facts)
        }
        Val::Constructor(intrinsic) if ERRORS.contains(intrinsic) => failure(state, window),
        Val::Constructor(Intrinsic::Object) if window.count == 0 => cx
            .bodies
            .literal_class(cx.function, pc)
            .map(Val::Object)
            .ok_or_else(|| "an object construction at no site".into()),
        // A constructor no round has solved yet: its object follows in a later round.
        Val::Unset => Ok(Val::Unset),
        other => Err(format!("a construction of {other:?}")),
    }
}

/// `new Array(n)` of an int32 `n` the build knows is a literal of `n` holes, each `undefined` until a store
/// fills it: a fixed count of words, as `[,,]`'s.
fn constructed_sized_array(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    window: RegisterWindow,
    facts: &mut Facts,
) -> Result<Val, String> {
    let site = (cx.function, pc as u32);
    match register(state, window.base)? {
        Val::Int(range) if range.min == range.max && range.min >= 0 => {
            sized_holes(facts, site, range.min as usize);
        }
        // An n the build bounds but does not know: a growing array of n holes, whose record takes n at run
        // time (`heap_emit::construct`).
        Val::Int(range) if range.min >= 0 => facts.push(site, &Val::Undefined),
        Val::Unset => return Ok(Val::Unset),
        other => return Err(format!("new Array of {other:?}")),
    }
    Ok(Val::Array(site.0, site.1))
}

/// Records the `length` holes of `new Array(length)` at `site`, each `undefined` until a store fills it
/// (`Facts::sized`, `Facts::arrays`).
fn sized_holes(facts: &mut Facts, site: (u32, u32), length: usize) {
    if !facts.sized.contains(&(site, length)) {
        facts.sized.push((site, length));
    }
    let elements = facts.elements_of(site);
    elements.resize(length.max(elements.len()), Val::Unset);
    for element in elements.iter_mut() {
        *element = element.join(&Val::Undefined);
    }
}

/// `new Error(message)`, and `Error(message)`, which constructs as `new` does (ECMA-262 §20.5.1.1): an error record
/// whose message is the message's text (`Emitter::failure`).
pub(in crate::aot::residual) fn failure(
    state: &[Val],
    window: RegisterWindow,
) -> Result<Val, String> {
    match (window.count, register(state, window.base)) {
        (0, _) => Ok(Val::Failure),
        (1, Ok(Val::Unset)) => Ok(Val::Unset),
        (1, Ok(message)) if ops::printable(&message).is_ok() => Ok(Val::Failure),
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
/// value joins, as a construction's stores would.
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
    for (atom, value) in atoms.iter().zip(&values) {
        let value = register(state, *value)?;
        if matches!(value, Val::Method(_)) {
            return Err("a literal of a union's method".into());
        }
        facts.store_field(class, *atom, &value);
    }
    Ok(Val::Object(class))
}
