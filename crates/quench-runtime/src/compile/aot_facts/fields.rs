//! The field facts of one instruction: the owner an object's field read or store names, the type
//! and class the read takes, and the fixed array it may hold.

use super::effects::{decoded, Ctx};
use super::value::{Class, Fact, FixedArray, Key, Origin, PrototypeBase};
use crate::bytecode::WideInstruction;
use crate::staged::Operation;
use crate::typed_ir::Type;

pub(super) fn member_type(ctx: &Ctx<'_>, owner: Option<Fact>, atom: u32) -> (Type, Class) {
    let Some(types) = ctx.types else { return (Type::ANY, Class::Many) };
    // An owner that holds no object yet (the solve's bottom) reads none: the class comes with a
    // later pass, and the name's other classes (a scheduler's `queue` method) must not seed it.
    if owner.is_some_and(|owner| owner.class == Class::Never) { return (Type::NEVER, Class::Never); }
    let site = owner.and_then(Fact::class_site);
    // A class's own stores of the name win over every other class that stores the same name: a
    // task control block's `queue` is its packet, a scheduler's is its method. A class that stores
    // none of its own reads `undefined`, not another class's value (the class's shape is the
    // authority; an inherited property is a prototype fact a later solve adds).
    let ty = site.map_or_else(|| types.field(atom), |(class, instance, _)| types.field_on(class, instance, atom)
        .unwrap_or_else(|| Type::language(crate::ValueType::Undefined)));
    let class = site.and_then(|(class, instance, _)| types.class_on(class, instance, atom))
        .unwrap_or_else(|| types.class(Key::Member(atom)));
    (ty, class)
}

/// The object a named field read or store at `instruction` reads or stores: a `GetField`'s base (a
/// nested lookup's last owner, the value of its first field), a `SetField`'s base or the function's `this`.
pub(super) fn field_owner(ctx: &Ctx<'_>, instruction: WideInstruction, state: &[Fact]) -> Option<Fact> {
    if matches!(instruction.op().class(), crate::bytecode::Class::GetField) {
        return match instruction.field_lookup()? {
            crate::bytecode::FieldLookup::Atom { base, .. } => base_fact(ctx, base, state),
            crate::bytecode::FieldLookup::Site(index) => {
                let (base, first, second) = ctx.scope.site_paths.get(index).copied().flatten()?;
                let owner = base_fact(ctx, base, state);
                if second.is_none() { return owner; }
                let (ty, class) = member_type(ctx, owner, first);
                Some(Fact::of_class(ty, class))
            }
        };
    }
    match decoded(instruction) {
        Some(Operation::SetField { base: Some(base), .. }) => state.get(usize::from(base)).copied(),
        Some(Operation::SetField { base: None, .. }) if !ctx.is_root => Some(this_fact(ctx)),
        _ => None,
    }
}

/// The fact of a field lookup's base: its register's, or the function's own `this`.
pub(super) fn base_fact(ctx: &Ctx<'_>, base: crate::bytecode::FieldBase, state: &[Fact]) -> Option<Fact> {
    match base.register_index() {
        Some(register) => state.get(usize::from(register)).copied(),
        None if base == crate::bytecode::FieldBase::THIS && !ctx.is_root => Some(this_fact(ctx)),
        None => None,
    }
}

/// The fact of the function's `this`: the join of its receivers' types and classes (`types::Types::this`).
pub(super) fn this_fact(ctx: &Ctx<'_>) -> Fact {
    ctx.types.map_or(Fact::UNKNOWN, |types| Fact::of_class(types.this(ctx.id), types.this_class(ctx.id)))
}

/// What a register of fact `base` names whose `prototype` a read takes: a closure, or a binding.
pub(super) fn prototype_base(base: Fact) -> Option<PrototypeBase> {
    if let Some(function) = base.ty.body_index() { return Some(PrototypeBase::Closure(function)); }
    match base.origin? {
        Origin::Binding(key) => Some(PrototypeBase::Binding(key)),
        _ => None,
    }
}


pub(super) fn element_value(ctx: &Ctx<'_>, base: Fact) -> Fact {
    let Some(types) = ctx.types else { return Fact::UNKNOWN };
    let Some(key) = base.element_key() else { return Fact::UNKNOWN };
    // A field's array carries the elements its stores proved; a local array its site's.
    let array = base.array.or_else(|| types.array(key));
    let ty = array.map_or_else(|| types.binding(key), |array| array.element);
    // The array's own element class is the proof; the name's class is only the fallback.
    let class = array.map_or_else(|| types.class(key), |array| array.class);
    Fact::of_class(ty.join(Type::language(crate::ValueType::Undefined)), class)
}

/// The fixed array a read of field `atom` off `owner` takes (`Types::array`): the class's own array,
/// else the name's.
pub(super) fn member_array(ctx: &Ctx<'_>, owner: Option<Fact>, atom: u32) -> Option<FixedArray> {
    let types = ctx.types?;
    let site = owner.and_then(Fact::class_site);
    site.and_then(|(class, instance, _)| types.array(Key::MemberOn { class, instance, atom }))
        .or_else(|| types.array(Key::Member(atom)))
}

