//! Field stores and loads on the heap: a store joins its value into the class's field (a method, a prototype's
//! replacement or a closure's static record where the target is one), a load reads the kind a field of the object's
//! class, union, or array literal defines.
use super::super::kinds::{self, Context, Val, register};
use super::super::union;
use super::NULL_FAULT_BYTES;
use super::facts::Facts;
use super::this_homes::{STORED_HOME, this_atom, this_home};
use quench_runtime::bytecode::WideInstruction;
use quench_runtime::typed_ir::IntRange;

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

/// Joins a field store's value into its class's field.
pub(in crate::aot::residual) fn store_field(
    cx: &Context<'_>,
    state: &mut [Val],
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<(), String> {
    let value = register(state, instruction.register_a())?;
    if !matches!(value, Val::Method(_)) && store_through_this(cx, state, instruction, &value) {
        return Ok(());
    }
    match store_target(cx, state, instruction)? {
        _ if matches!(value, Val::Method(_)) => Err("a store of a union's method".into()),
        target => store_into(cx, target, instruction, facts, &value),
    }
}

/// Records a store to `this`'s own field in its home, where it is published later (`publish`); a store through
/// another reference may be to `this`, so the field then holds either. Returns whether the store is done.
fn store_through_this(
    cx: &Context<'_>,
    state: &mut [Val],
    instruction: WideInstruction,
    value: &Val,
) -> bool {
    let Some(home) = this_home(cx, instruction.atom_index()) else {
        return false;
    };
    // The store ends the bounds that held to the field's last value.
    kinds::unbind(state, home);
    // A store through `this` is the field's value from here on, published where another can read it.
    if this_atom(instruction).is_some() {
        state[home] = value.clone();
        state[home + STORED_HOME] = Val::Bool(true);
        return true;
    }
    state[home] = state[home].join(value);
    false
}

/// Joins a field store's value into the field of the object `target` (`store_target`).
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
        Val::Union(classes, _) => union::store_field(facts, &classes, atom, value),
        Val::Prototype(class) => store_prototype_field(facts, class, atom, value)?,
        // A replaced prototype: the next link of its class's chain (`Facts::protos`).
        Val::Closure(class) if cx.program.atoms.get(atom as usize) == Some("prototype") => {
            facts.store_prototype(class, value)?
        }
        target @ (Val::Closure(_) | Val::Math | Val::Constructor(_)) => {
            if let Some(record) = facts.record(&target) {
                facts.store_static(record, atom, value)
            }
        }
        Val::Unset | Val::Null | Val::Nullish(None) => {}
        other => return Err(format!("a field store to {other:?}")),
    }
    Ok(())
}

/// A store to a class's prototype (`C.prototype.f = v`): a method, or the `null` every object of the class starts with.
fn store_prototype_field(
    facts: &mut Facts,
    class: u32,
    atom: u32,
    value: &Val,
) -> Result<(), String> {
    match value {
        Val::Closure(_) | Val::Unset => facts.store_method(facts.prototype(class), atom, value),
        // A prototype's `null` is the field's start in every object of the class (`Facts::defaults`).
        Val::Null => {
            facts.store_field(class, atom, value);
            if let Some(defaults) = facts.defaults.get_mut(class as usize) {
                if !defaults.contains(&atom) {
                    defaults.push(atom);
                }
            }
        }
        _ => return Err(format!("a field store to {:?}", Val::Prototype(class))),
    }
    Ok(())
}

/// The kind of field `atom` of a non-null object `base`; nothing yet where the base is null
/// or unknown so far, which a later round's join may make an object (the code reads no field
/// of a base the solved kinds leave null).
pub(in crate::aot::residual) fn load_field(
    cx: &Context<'_>,
    base: &Val,
    atom: u32,
) -> Result<Val, String> {
    match base {
        Val::Object(class) | Val::Ref(class) | Val::Nullish(Some(class)) => {
            object_field(cx, base, *class, atom)
        }
        // A union's field: the join of its members' kinds, where a member's method is the field's kind.
        Val::Union(classes, _) => {
            union::load_field(cx.facts, classes, atom, cx.program.atoms.get(atom as usize)).map_err(
                |reason| {
                    format!(
                        "{reason} {:?} {classes:?}",
                        cx.program.atoms.get(atom as usize)
                    )
                },
            )
        }
        // A union of growing arrays' length is any member's record's length word, an int32 at least 0 (no bound of one
        // member's length holds for another's, so it is not a `Length`).
        Val::Arrays(sites) => arrays_field(cx, sites, atom),
        // An array literal's length, and its `push`, a Static method of the array.
        Val::Array(function, pc) => array_field(cx, (*function, *pc), atom),
        // `undefined`'s word is 0 as `null`'s is (`Homes::read`): its field read faults the same.
        Val::Null | Val::Undefined | Val::Nullish(None) | Val::Unset => Ok(Val::Unset),
        other => Err(format!("a field of {other:?}, which may be null")),
    }
}

/// The field `atom` of a non-null object of `class` (`base`): a method its prototype holds, which no field of the
/// object shadows, or the field's kind where the object's size keeps a null base faulting at the edge.
fn object_field(cx: &Context<'_>, base: &Val, class: u32, atom: u32) -> Result<Val, String> {
    if cx.facts.method(class, atom).is_some() {
        // A method the class's prototype holds, which no field of the object shadows: the closure, Static.
        return match cx.facts.field(class, atom) {
            None => Ok(cx.facts.method(class, atom).cloned().unwrap_or(Val::Unset)),
            Some(_) => Err("a field that shadows a method".into()),
        };
    }
    if cx.facts.size(class) >= NULL_FAULT_BYTES {
        return Err(format!("a field of {base:?}, which may be null"));
    }
    // A null object faults on its first page (fields lie under `NULL_FAULT_BYTES`): the
    // hardware checks it at the edge, so the read emits no test.
    Ok(match cx.facts.field(class, atom) {
        Some((_, kind)) => kind.clone(),
        // A non-null object's field no store writes, once every store is joined, and that `Object.prototype`
        // does not hold: absent, so `undefined` (no load; a maybe-null object's read keeps its fault).
        None if cx.facts.settled
            && matches!(base, Val::Object(_))
            && cx.program.atoms.get(atom as usize).is_some_and(|name| {
                !quench_runtime::vm::native_rows::object_prototype_has(name)
            }) =>
        {
            Val::Undefined
        }
        None => Val::Unset,
    })
}

/// The `length` of a union of growing arrays (`sites`), an int32 at least 0; its other properties are refused.
fn arrays_field(cx: &Context<'_>, sites: &[(u32, u32)], atom: u32) -> Result<Val, String> {
    match cx.program.atoms.get(atom as usize) {
        Some("length") => {
            union::union_site(cx.facts, sites)?;
            Ok(Val::Int(
                IntRange::bounds(0, IntRange::FULL.max).unwrap_or(IntRange::FULL),
            ))
        }
        name => Err(format!("the field {name:?} of a union of arrays")),
    }
}

/// The property `atom` of the array literal at `site`: its `length`, or its `push`, `pop` and `join` methods.
fn array_field(cx: &Context<'_>, site: (u32, u32), atom: u32) -> Result<Val, String> {
    let keys = cx.facts.keys;
    if keys.length == Some(atom) {
        return Ok(Val::Length(kinds::Bound {
            site,
            holder: kinds::UNHELD,
        }));
    }
    if keys.push == Some(atom) {
        return Ok(Val::Push(site));
    }
    if keys.pop == Some(atom) {
        return Ok(Val::Pop(site));
    }
    if keys.join == Some(atom) {
        return Ok(Val::Join(site));
    }
    Err(format!(
        "the field {:?} of an array",
        cx.program.atoms.get(atom as usize)
    ))
}
