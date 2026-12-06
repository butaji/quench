//! The fields of objects: the object a field store or literal writes, the joins a store makes
//! into a class's fields and prototypes, and the kind a read of a field gives (`load_field`).
use super::*;
use crate::aot::residual::ops::Property;

/// The object a field store writes: `this` or a register, which must be an object.
fn store_target(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Result<Val, String> {
    match written_object(instruction) {
        Some(object) => register(state, object),
        None => Ok(cx.this.clone()),
    }
}

/// The register of the object a named field write writes, `None` for `this`: a store with no receiver register
/// writes `this`; a definition's object, as a store's, is field B's register.
pub(in crate::aot::residual) fn written_object(
    instruction: WideInstruction,
) -> Option<quench_runtime::bytecode::Register> {
    match (
        instruction.op().field_store(),
        instruction.field_store_register(),
    ) {
        (Some(_), None) => None,
        _ => Some(instruction.register_b()),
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

/// Joins a field store's value into its class's field.
pub(in crate::aot::residual) fn store_field(
    cx: &Context<'_>,
    state: &mut [Val],
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<(), String> {
    let value = register(state, instruction.register_a())?;
    if !matches!(value, Val::Method(_)) && this_store(cx, state, instruction, &value) {
        return Ok(());
    }
    let target = store_target(cx, state, instruction)?;
    if matches!(value, Val::Method(_)) {
        return Err("a store of a union's method".into());
    }
    store_into(cx, target, instruction, facts, &value)
}

/// Records a store through `this` in `this`'s field home (`this_home`): where the store writes `this` (`this_atom`) it is
/// the field's value until it is published, and `true` is returned; where another reference may be `this`, the field
/// holds either, and `false` is returned.
fn this_store(
    cx: &Context<'_>,
    state: &mut [Val],
    instruction: WideInstruction,
    value: &Val,
) -> bool {
    let Some(home) = this_home(cx, instruction.atom_index()) else {
        return false;
    };
    // The store ends the bounds that held to the field's last value.
    super::kinds::unbind(state, home);
    // A store through `this` is the field's value from here on, published where another can read it.
    if this_atom(instruction).is_some() {
        state[home] = value.clone();
        state[home + 1] = Val::Bool(true);
        return true;
    }
    // A store through another reference may be to `this`: the field holds either.
    state[home] = state[home].join(value);
    false
}

/// Joins a field store's value into the field of the object `target` the store writes, by what the target is.
fn store_into(
    cx: &Context<'_>,
    target: Val,
    instruction: WideInstruction,
    facts: &mut Facts,
    value: &Val,
) -> Result<(), String> {
    let atom = instruction.atom_index();
    match target {
        Val::Object(class) => facts.store_field(class, atom, value),
        // A maybe-null object's store, as its read, faults on the first page where it is null (its fields lie
        // under `NULL_FAULT_BYTES`), and that fault is the TypeError: no test.
        Val::Ref(class) | Val::Nullish(Some(class)) if cx.facts.size(class) < NULL_FAULT_BYTES => {
            facts.store_field(class, atom, value)
        }
        Val::Union(classes, _) => super::union::store_field(facts, &classes.get(), atom, value),
        Val::Prototype(class) if matches!(value, Val::Closure(_) | Val::Unset) => {
            facts.store_method(facts.prototype(class), atom, value)
        }
        Val::Prototype(class) if *value == Val::Null => store_default(facts, class, atom, value),
        // A replaced prototype: the next link of its class's chain (`Facts::protos`).
        Val::Closure(class) if cx.program.atoms.get(atom as usize) == Some("prototype") => {
            facts.store_prototype(class, value)?
        }
        target @ (Val::Closure(_) | Val::Math | Val::Constructor(_)) => {
            store_static_of(facts, &target, atom, value)
        }
        Val::Unset | Val::Null | Val::Nullish(None) => {}
        other => return Err(format!("a field store to {other:?}")),
    }
    Ok(())
}

/// A `null` stored to a prototype's field: the field's start in every object of the class (`Facts::defaults`).
fn store_default(facts: &mut Facts, class: u32, atom: u32, value: &Val) {
    facts.store_field(class, atom, value);
    if let Some(defaults) = facts.defaults.get_mut(class as usize) {
        if !defaults.contains(&atom) {
            defaults.push(atom);
        }
    }
}

/// A store to the own field of a closure, `Math` or an intrinsic constructor: its static record's (`Facts::statics`).
fn store_static_of(facts: &mut Facts, target: &Val, atom: u32, value: &Val) {
    if let Some(record) = facts.record(target) {
        facts.store_static(record, atom, value);
    }
}

/// The kind of field `atom` of a non-null object `base`; nothing yet where the base is null
/// or unknown so far, which a later round's join may make an object (the code reads no field
/// of a base the solved kinds leave null).
/// The kind of field `atom` of a non-null object `base`; nothing yet where the base is null or unknown so far, which a
/// later round's join may make an object (the code reads no field of a base the solved kinds leave null).
pub(in crate::aot::residual) fn load_field(
    cx: &Context<'_>,
    base: &Val,
    atom: u32,
) -> Result<Val, String> {
    let name = cx.program.atoms.get(atom as usize);
    match base {
        // A method the class's prototype holds, which no field of the object shadows: the closure, Static.
        Val::Object(class) | Val::Ref(class) | Val::Nullish(Some(class))
            if cx.facts.method(*class, atom).is_some() =>
        {
            method_read(cx, *class, atom)
        }
        // A null object faults on its first page (fields lie under `NULL_FAULT_BYTES`): the
        // hardware checks it at the edge, so the read emits no test.
        Val::Object(class) | Val::Ref(class) | Val::Nullish(Some(class))
            if cx.facts.size(*class) < NULL_FAULT_BYTES =>
        {
            Ok(object_field(cx, base, *class, atom))
        }
        Val::Union(classes, _) => super::union::load_field(cx.facts, &classes.get(), atom, name)
            .map_err(|reason| format!("{reason} {name:?} {classes:?}")),
        Val::Arrays(sites) => union_arrays_field(cx.facts, sites, name),
        // An array literal's length, and its `push`, a Static method of the array.
        Val::Array(function, pc) => array_field(*function, *pc, name),
        // `undefined`'s word is 0 as `null`'s is (`Homes::read`): its field read faults the same.
        Val::Null | Val::Undefined | Val::Nullish(None) | Val::Unset => Ok(Val::Unset),
        other => Err(format!("a field of {other:?}, which may be null")),
    }
}

/// The field `name` of a union of growing arrays: its length is any member's record's length word, an int32 at least 0
/// (no bound of one member's length holds for another's, so it is not a `Length`).
fn union_arrays_field(
    facts: &Facts,
    sites: &Held<[(u32, u32)]>,
    name: Option<&str>,
) -> Result<Val, String> {
    match name {
        Some("length") => {
            super::union::union_site(facts, &sites.get())?;
            Ok(Val::Int(
                IntRange::bounds(0, IntRange::FULL.max).unwrap_or(IntRange::FULL),
            ))
        }
        name => Err(format!("the field {name:?} of a union of arrays")),
    }
}

/// The method `class`'s prototype holds for `atom`, which an object of `class` reads where no own field shadows it.
fn method_read(cx: &Context<'_>, class: u32, atom: u32) -> Result<Val, String> {
    match cx.facts.field(class, atom) {
        None => Ok(cx.facts.method(class, atom).cloned().unwrap_or(Val::Unset)),
        Some(_) => Err(format!(
            "the field {:?} that shadows a method",
            cx.program.atoms.get(atom as usize)
        )),
    }
}

/// The kind of field `atom` of an object of `class` (`base`, an object or a maybe-null one) whose record lies under the
/// fault page: its field's kind, `undefined` where a non-null object's field no store writes and no prototype holds.
fn object_field(cx: &Context<'_>, base: &Val, class: u32, atom: u32) -> Val {
    match cx.facts.field(class, atom) {
        Some((_, kind)) => kind.clone(),
        // A non-null object's field no store writes, once every store is joined, and that neither a link of its
        // prototype chain (`inherited`) nor `Object.prototype` holds: absent, so `undefined` (no load; a
        // maybe-null object's read keeps its fault).
        None if cx.facts.settled()
            && matches!(base, Val::Object(_))
            && cx.facts.inherited(class, atom).is_none()
            && cx.program.atoms.get(atom as usize).is_some_and(|name| {
                !quench_runtime::vm::native_rows::object_prototype_has(name)
            }) =>
        {
            Val::Undefined
        }
        None => Val::Unset,
    }
}

/// The field `name` of an array literal at (`function`, `pc`): its `length`, and its `push`, `pop` and `join`, the
/// Static methods of the array.
fn array_field(function: u32, pc: u32, name: Option<&str>) -> Result<Val, String> {
    if name == Some("length") {
        return Ok(Val::Length(super::kinds::Bound {
            site: (function, pc),
            holder: super::kinds::UNHELD,
        }));
    }
    match crate::aot::residual::ops::property(name) {
        Some(Property::Push) => Ok(Val::Push((function, pc))),
        Some(Property::Pop) => Ok(Val::Pop((function, pc))),
        Some(Property::Join) => Ok(Val::Join((function, pc))),
        _ => Err(format!("the field {name:?} of an array")),
    }
}
