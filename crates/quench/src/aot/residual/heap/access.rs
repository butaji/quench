//! The fields of the heap as code reads and writes them: a store's target and value, a load's kind, and the prototype
//! and static cases of both.
use super::super::kinds::{Bound, Context, UNHELD, Val, register};
use super::super::ops::{Keyed, keyed};
use super::this_fields::{STORED_FLAG, this_atom, this_home};
use super::*;
use quench_runtime::bytecode::WideInstruction;
use quench_runtime::tier_surface::Native;
use quench_runtime::typed_ir::IntRange;
use quench_runtime::vm::native_rows::{Holder, holder_native};

/// The object a field store writes: `this` or a register, which must be an object.
pub(in crate::aot::residual) fn store_target(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
) -> Result<Val, String> {
    match written_object(instruction) {
        Some(object) => register(state, object),
        None => Ok(*cx.this),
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
    let atom = instruction.atom_index();
    if !matches!(value, Val::Method(_)) {
        if let Some(home) = this_home(cx, atom) {
            if store_this_field(state, home, instruction, (&value, &cx.facts.run.lattice)) {
                return Ok(());
            }
        }
    }
    let target = store_target(cx, state, instruction)?;
    if matches!(value, Val::Method(_)) {
        return Err("a store of a union's method".into());
    }
    store_into(cx, target, atom, &value, facts)
}

/// An indexed store whose key the program's key rule names a property of (`ops::keyed`): the named store of that atom,
/// whose field holds `nil` until its first store (a table's string key is absent until set). `false` where the key goes
/// to the element store.
pub(in crate::aot::residual) fn store_named_key(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<bool, String> {
    let atom = match keyed(cx.program, &register(state, instruction.register_c())?)? {
        Keyed::Element => return Ok(false),
        Keyed::Unsolved => return Ok(true),
        Keyed::Valued => return Err("a store of a table's value-keyed entry".into()),
        Keyed::Named(atom) => atom,
    };
    let value = register(state, instruction.register_a())?;
    if matches!(value, Val::Method(_)) {
        return Err("a store of a union's method".into());
    }
    let target = register(state, instruction.register_b())?;
    store_into(
        cx,
        target,
        atom,
        &value.join(&Val::Undefined, &cx.facts.run.lattice),
        facts,
    )?;
    Ok(true)
}

/// Records a store of `value` into `this`'s field at `home`: a store through `this` is the field's value and is
/// flagged stored, to be published (`publish`), and it ends the store (`true`). Any other store may be to `this`, so
/// the field holds either its kind or the value's (`false`).
fn store_this_field(
    state: &mut [Val],
    home: usize,
    instruction: WideInstruction,
    (value, lattice): (&Val, &super::super::kinds::Lattice),
) -> bool {
    // The store ends the bounds that held to the field's last value.
    super::super::kinds::unbind(state, home);
    // A store through `this` is the field's value from here on, published where another can read it.
    if this_atom(instruction).is_some() {
        state[home] = *value;
        state[home + STORED_FLAG] = Val::Bool(true);
        return true;
    }
    // A store through another reference may be to `this`: the field holds either.
    state[home] = state[home].join(value, lattice);
    false
}

/// Joins `value` into field `atom` of the object `target` (`store_target`), by the object's form.
fn store_into(
    cx: &Context<'_>,
    target: Val,
    atom: u32,
    value: &Val,
    facts: &mut Facts,
) -> Result<(), String> {
    match target {
        Val::Object(class) => facts.store_field(class, atom, value),
        // A maybe-null object's store, as its read, faults on the first page where it is null (its fields lie
        // under `NULL_FAULT_BYTES`), and that fault is the TypeError: no test.
        Val::Ref(class) | Val::Nullish(Some(class)) if cx.facts.size(class) < NULL_FAULT_BYTES => {
            facts.store_field(class, atom, value)
        }
        Val::Union(classes, _) => {
            super::super::union::store_field(facts, &classes.get(), atom, value)
        }
        Val::Prototype(class) if matches!(value, Val::Closure(_) | Val::Unset) => {
            facts.store_method(facts.prototype(class), atom, value)
        }
        // A prototype's `null` is the field's start in every object of the class (`Facts::defaults`).
        Val::Prototype(class) if *value == Val::Null => store_default(facts, class, atom, value),
        // A replaced prototype: the next link of its class's chain (`Facts::protos`).
        Val::Closure(class) if cx.program.atoms.get(atom as usize) == Some("prototype") => {
            facts.store_prototype(class, value)?
        }
        target @ (Val::Closure(_) | Val::Math | Val::Constructor(_)) => {
            store_record(facts, &target, atom, value)
        }
        Val::Unset | Val::Null | Val::Nullish(None) => {}
        other => return Err(format!("a field store to {other:?}")),
    }
    Ok(())
}

/// A prototype's `null` for field `atom`: the field starts `null` in every object of `class` (`Facts::defaults`).
fn store_default(facts: &mut Facts, class: u32, atom: u32, value: &Val) {
    facts.store_field(class, atom, value);
    if let Some(defaults) = facts.defaults.get_mut(class as usize) {
        if !defaults.contains(&atom) {
            defaults.push(atom);
        }
    }
}

/// Joins `value` into own field `atom` of the static record of `target`, a closure, an intrinsic constructor or
/// `Math`, which the build holds whole (`Facts::record`).
fn store_record(facts: &mut Facts, target: &Val, atom: u32, value: &Val) {
    if let Some(record) = facts.record(target) {
        facts.store_static(record, atom, value);
    }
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
            object_load(cx, base, *class, atom)
        }
        Val::Union(classes, _) => super::super::union::load_field(
            cx.facts,
            &classes.get(),
            atom,
            cx.program.atoms.get(atom as usize),
        )
        .map_err(|reason| {
            format!(
                "{reason} {:?} {classes:?}",
                cx.program.atoms.get(atom as usize)
            )
        }),
        Val::Arrays(sites) => arrays_union_field(cx, &sites.get(), atom),
        // An array literal's length, and its `push`, `pop` and `join`, the Static methods of the array.
        Val::Array(function, pc) => array_field(cx, (*function, *pc), atom),
        // `undefined`'s word is 0 as `null`'s is (`Homes::read`): its field read faults the same.
        Val::Null | Val::Undefined | Val::Nullish(None) | Val::Unset => Ok(Val::Unset),
        other => Err(format!("a field of {other:?}, which may be null")),
    }
}

/// The field `atom` of an object-like base of `class`: a method the class's prototype holds, which no field of the
/// object shadows (`Static`), else the field itself where the object is null-faulting (its size below
/// `NULL_FAULT_BYTES`: the hardware checks it at the edge, so the read emits no test). Any other is an error.
fn object_load(cx: &Context<'_>, base: &Val, class: u32, atom: u32) -> Result<Val, String> {
    if cx.facts.method(class, atom).is_some() {
        return method_field(cx, class, atom);
    }
    if cx.facts.size(class) < NULL_FAULT_BYTES {
        return Ok(object_field(cx, base, class, atom));
    }
    Err(format!("a field of {base:?}, which may be null"))
}

/// The field `atom` of a union of growing arrays: its `length`, any member's record's length word, an int32 at least 0
/// (no bound of one member's length holds for another's, so it is not a `Length`).
fn arrays_union_field(cx: &Context<'_>, sites: &[(u32, u32)], atom: u32) -> Result<Val, String> {
    match cx.program.atoms.get(atom as usize) {
        Some("length") => {
            super::super::union::union_site(cx.facts, sites)?;
            Ok(Val::Int(IntRange::NON_NEGATIVE))
        }
        name => Err(format!("the field {name:?} of a union of arrays")),
    }
}

/// The method of `class` that an object of it reads as `atom`, where no own field of the class shadows it: a field
/// that does is an error.
fn method_field(cx: &Context<'_>, class: u32, atom: u32) -> Result<Val, String> {
    match cx.facts.field(class, atom) {
        None => Ok(cx.facts.method(class, atom).cloned().unwrap_or(Val::Unset)),
        Some(_) => Err(format!(
            "the field {:?} that shadows a method",
            cx.program.atoms.get(atom as usize)
        )),
    }
}

/// The field `atom` of a null-faulting object of `class`, `base` (its size is below `NULL_FAULT_BYTES`): the kind the
/// layout holds for it. Where no store writes it, a non-null object's field that neither a link of its prototype chain
/// (`inherited`) nor `Object.prototype` holds, once every store is joined, is absent: `undefined` (no load; a maybe-null
/// object's read keeps its fault). Otherwise nothing yet.
fn object_field(cx: &Context<'_>, base: &Val, class: u32, atom: u32) -> Val {
    match cx.facts.field(class, atom) {
        Some((_, kind)) => *kind,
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

/// The field `atom` of the array literal at `site`: its `length`, or the `push`, `pop` or `join` that the Array
/// prototype's own rows name (`holder_native`), each a Static method of the array.
fn array_field(cx: &Context<'_>, site: (u32, u32), atom: u32) -> Result<Val, String> {
    match cx.program.atoms.get(atom as usize) {
        Some("length") => Ok(Val::Length(Bound {
            site,
            holder: UNHELD,
        })),
        name => match name.and_then(|name| holder_native(Holder::ArrayPrototype, name)) {
            Some(Native::ArrayPush) => Ok(Val::Push(site)),
            Some(Native::ArrayPop) => Ok(Val::Pop(site)),
            Some(Native::ArrayJoin) => Ok(Val::Join(site)),
            _ => Err(format!("the field {name:?} of an array")),
        },
    }
}
