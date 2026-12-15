//! What one instruction does to a function's register facts, and to the bindings it writes.

#[path = "effects/numbers.rs"]
mod numbers;
#[path = "effects/stores.rs"]
mod stores;
#[path = "effects/values.rs"]
mod values;

use self::stores::{write, writes};
use self::values::value_of;
use super::scope::Scope;
use super::value::{Class, AotSlot, Key, Origin, PrototypeBase};
use crate::bytecode::WideInstruction;
use crate::staged::{DecodeContext, Operation};
use crate::typed_ir::Type;

/// The function an instruction belongs to, and where its parameters end.
pub(super) struct Ctx<'a> {
    /// The function's id: the owner of its own environment and frame slots.
    pub(super) id: u32,
    /// The PC after the parameters' initialization: stores before it bind arguments.
    pub(super) parameter_end: usize,
    /// Whether the function is a root, whose `this` is the global object in a script.
    pub(super) is_root: bool,
    pub(super) scope: &'a Scope,
    /// Bindings the census proved hold one closure, so their loads carry its fact too.
    pub(super) resolved: &'a std::collections::BTreeMap<Key, u32>,
    pub(super) registers: usize,
    /// The field and return types the pass before found (`types`), which this pass's field reads
    /// and calls take; `None` in the passes that find call targets, which read them as any value.
    pub(super) types: Option<&'a super::types::Types>,
    /// The program's method sites, which a method call's operands are read from (`staged::Invocation`).
    pub(super) decode: crate::staged::DecodeContext<'a>,
    /// The registers the method sites list as their arguments (`ResidualProgram::method_arguments`).
    pub(super) records: &'a [crate::bytecode::Register],
}

/// What an instruction does beyond its registers: the bindings it writes, and whether it makes
/// writes the analysis cannot follow.
#[derive(Default)]
pub(super) struct Events {
    pub(super) writes: Vec<(Key, AotSlot)>,
    pub(super) wild_global: bool,
    pub(super) wild_owner: bool,
    /// Whether a store through a key the analysis cannot name may write a named property.
    pub(super) wild_member: bool,
    /// The named property a store writes into a function's `prototype` (`Origin::Prototype`).
    pub(super) prototype_write: Option<(PrototypeBase, u32)>,
}

/// The staged operation an instruction decodes to, with no constants or sites resolved.
pub(super) type Decoded = Option<Operation<(), ()>>;

/// The staged operation of `instruction`, with no constants or sites resolved.
pub(super) fn decoded(instruction: WideInstruction) -> Decoded {
    Operation::<(), ()>::decode_completed(instruction, DecodeContext::EMPTY)
        .or_else(|| Operation::<(), ()>::decode_literal_completed_with(instruction, None, || ()))
        .map(|(operation, _)| operation)
}

/// Applies `instruction` at `pc` to `state`, the facts before it, and returns its binding effects.
pub(super) fn step(
    ctx: &Ctx<'_>,
    pc: usize,
    instruction: WideInstruction,
    state: &mut [AotSlot],
) -> Events {
    let mut events = Events::default();
    let operation = decoded(instruction);
    let typed_operation = typed_decoded(ctx, instruction, operation);
    let value = call_result(
        ctx,
        pc,
        value_of(ctx, instruction, typed_operation, state, &mut events),
    );
    return_writes(ctx, instruction, state, value, &mut events);
    // A numeric operation that stores its result into a local writes that slot with the value.
    if let Some(local) = instruction.numeric_local_target() {
        write(
            ctx,
            pc,
            true,
            &mut events,
            ctx.scope.binding(ctx.id, local),
            value,
        );
    }
    writes(ctx, pc, instruction, operation, state, &mut events);
    define_registers(instruction, state, value);
    events
}

/// The operation a typed pass reads each value through the program's tables (`Ctx::decode`): an operator
/// with a constant operand decodes only with them.
fn typed_decoded(ctx: &Ctx<'_>, instruction: WideInstruction, operation: Decoded) -> Decoded {
    match ctx.types {
        Some(_) => Operation::<(), ()>::decode_completed(instruction, ctx.decode)
            .map(|(operation, _)| operation)
            .or(operation),
        None => operation,
    }
}

/// A call whose callees the solve knows returns the join of their returns (`types::Types::call`).
fn call_result(ctx: &Ctx<'_>, pc: usize, value: AotSlot) -> AotSlot {
    match ctx.types {
        Some(types) => types.call(ctx.id, pc as u32).map_or(value, |ty| {
            AotSlot::of_class(ty, types.call_class(ctx.id, pc as u32))
        }),
        None => value,
    }
}

/// A return, or an operation whose result completes the frame, writes the function's result.
fn return_writes(
    ctx: &Ctx<'_>,
    instruction: WideInstruction,
    state: &[AotSlot],
    value: AotSlot,
    events: &mut Events,
) {
    if instruction.op().is_return() {
        events.writes.push((
            Key::Return(ctx.id),
            state[usize::from(instruction.register_a())],
        ));
    } else if instruction.returns_from_frame() {
        events.writes.push((Key::Return(ctx.id), value));
    }
}

/// Each register the instruction writes holds `value` where it defines it, and an unknown fact otherwise.
fn define_registers(instruction: WideInstruction, state: &mut [AotSlot], value: AotSlot) {
    let defined = instruction.defined_register();
    for register in instruction.written_registers() {
        state[usize::from(register)] = if Some(register) == defined {
            value
        } else {
            AotSlot::UNKNOWN
        };
    }
}

/// The type and class a read of field `atom` off `owner` takes (`types::Types::field`): the class the
/// stores into that field of `owner`'s class wrote (`Key::MemberOn`), else every store of the name's
/// (`Key::Member`); any value in the passes that find call targets.
fn member_type(ctx: &Ctx<'_>, owner: Option<AotSlot>, atom: u32) -> (Type, Class) {
    let Some(types) = ctx.types else {
        return (Type::ANY, Class::Many);
    };
    // An owner that holds no object yet (the solve's bottom, or only `null`) reads none: its class comes with a later pass.
    if owner.is_some_and(|owner| owner.class == Class::Never) {
        return (types.field(atom), Class::Never);
    }
    let on = owner
        .and_then(AotSlot::class_site)
        .and_then(|(class, instance, _)| types.class_on(class, instance, atom));
    (
        types.field(atom),
        on.unwrap_or_else(|| types.class(Key::Member(atom))),
    )
}

/// The object a named field read or store at `instruction` reads or stores: a `GetField`'s base (a nested
/// lookup's last owner, the value of its first field), a `SetField`'s base or the function's `this`.
pub(super) fn field_owner(
    ctx: &Ctx<'_>,
    instruction: WideInstruction,
    state: &[AotSlot],
) -> Option<AotSlot> {
    if matches!(instruction.op().class(), crate::bytecode::Class::GetField) {
        return match instruction.field_lookup()? {
            crate::bytecode::FieldLookup::Atom { base, .. } => base_fact(ctx, base, state),
            crate::bytecode::FieldLookup::Site(index) => {
                let (base, first, second) = ctx.scope.site_paths.get(index).copied().flatten()?;
                let owner = base_fact(ctx, base, state);
                if second.is_none() {
                    return owner;
                }
                let (ty, class) = member_type(ctx, owner, first);
                Some(AotSlot::of_class(ty, class))
            }
        };
    }
    match decoded(instruction) {
        Some(Operation::SetField {
            base: Some(base), ..
        }) => state.get(usize::from(base)).copied(),
        Some(Operation::SetField { base: None, .. }) if !ctx.is_root => Some(this_fact(ctx)),
        _ => None,
    }
}

/// The fact of a field lookup's base: its register's, or the function's own `this`.
fn base_fact(ctx: &Ctx<'_>, base: crate::bytecode::FieldBase, state: &[AotSlot]) -> Option<AotSlot> {
    match base.register_index() {
        Some(register) => state.get(usize::from(register)).copied(),
        None if base == crate::bytecode::FieldBase::THIS && !ctx.is_root => Some(this_fact(ctx)),
        None => None,
    }
}

/// The fact of the function's `this`: the join of its receivers' types and classes (`types::Types::this`).
fn this_fact(ctx: &Ctx<'_>) -> AotSlot {
    ctx.types.map_or(AotSlot::UNKNOWN, |types| {
        AotSlot::of_class(types.this(ctx.id), types.this_class(ctx.id))
    })
}

/// What a register of fact `base` names whose `prototype` a read takes: a closure, or a binding.
fn prototype_base(base: AotSlot) -> Option<PrototypeBase> {
    if let Some(function) = base.ty.body_index() {
        return Some(PrototypeBase::Closure(function));
    }
    match base.origin? {
        Origin::Binding(key) => Some(PrototypeBase::Binding(key)),
        _ => None,
    }
}
