//! The fact of the value an instruction defines, read from the facts before it.

use quench_edge::Lattice;
use super::numbers::{binary_value, number_value, operand_fact};
use super::*;
use crate::bytecode::{FieldBase, Traits};
use crate::staged::Allocation;

/// The fact of the value `instruction` defines, read from the facts before it.
pub(super) fn value_of(
    ctx: &Ctx<'_>,
    instruction: WideInstruction,
    operation: Decoded,
    state: &[Fact],
    events: &mut Events,
) -> Fact {
    constant_value(ctx, instruction)
        .or_else(|| field_read_value(ctx, instruction, state))
        .or_else(|| construct_value(ctx, instruction, state))
        .or_else(|| global_value(ctx, instruction, events))
        .or_else(|| closure_value(instruction))
        .or_else(|| typed_record_value(ctx, instruction, state))
        .unwrap_or_else(|| operation_value(ctx, instruction, operation, state))
}

/// Whether `instruction` reads a global name plainly (`LoadName`, `LoadNameCall`).
fn is_global_load(instruction: WideInstruction) -> bool {
    let traits = instruction.op().traits();
    traits.has(Traits::GLOBAL_NAME_ACCESS) && traits.has(Traits::NAME_LOAD)
}

/// The fact of a load from `key`: the closure the census proved there, else the binding.
/// In a typed pass a binding's load takes the join of its writes (`types::Types::binding`).
fn resolved(ctx: &Ctx<'_>, key: Key) -> Fact {
    ctx.resolved.get(&key).copied().map_or_else(
        || Fact {
            ty: ctx.types.map_or(Type::ANY, |types| types.binding(key)),
            origin: Some(Origin::Binding(key)),
            class: ctx.types.map_or(Class::Many, |types| types.class(key)),
        },
        Fact::closure,
    )
}

/// The fact of a constant load: the atom, the immediate or the Number its constant names.
fn constant_value(ctx: &Ctx<'_>, instruction: WideInstruction) -> Option<Fact> {
    let (_, index) = Operation::<(), ()>::decode_constant_load(instruction)?;
    let scope = ctx.scope;
    if let Some(atom) = scope.constant_atoms.get(index).copied().flatten() {
        return Some(Fact::atom(atom));
    }
    if let Some(ty) = scope.immediates.get(index).copied().flatten() {
        return Some(Fact::of(ty));
    }
    Some(
        scope
            .constants
            .get(index)
            .copied()
            .flatten()
            .map_or(Fact::UNKNOWN, Fact::number),
    )
}

/// The fact of a named field read. A method read (`o.m(...)`) also writes `this`, which takes no fact
/// (`step`): its value is the method all the same. A nested lookup (`base.first.second`) delivers its
/// last field's value.
fn field_read_value(ctx: &Ctx<'_>, instruction: WideInstruction, state: &[Fact]) -> Option<Fact> {
    let reads_value = matches!(instruction.op().class(), crate::bytecode::Class::GetField)
        && (instruction.result_flags() & !crate::bytecode::SET_THIS_REGISTER == 0
            || instruction.returns_from_frame());
    if !reads_value {
        return None;
    }
    match instruction.field_lookup()? {
        crate::bytecode::FieldLookup::Atom { atom, base, .. } => {
            Some(atom_read(ctx, atom, base, state))
        }
        crate::bytecode::FieldLookup::Site(index) => {
            let (base, first, second) = ctx.scope.site_paths.get(index).copied().flatten()?;
            Some(site_read(ctx, base, first, second, state))
        }
    }
}

/// The fact of reading `atom` off `base`: `F.prototype` is the object the methods of a function `F` are
/// stored on (`Origin::Prototype`); any other read takes the member's type and its owner's class.
fn atom_read(ctx: &Ctx<'_>, atom: Atom, base: FieldBase, state: &[Fact]) -> Fact {
    let owner = base
        .register_index()
        .map(|register| state[register.index()]);
    if ctx.scope.prototype == Some(atom)
        && let Some(prototype) = owner.and_then(prototype_base)
    {
        return Fact::from(Origin::Prototype(prototype));
    }
    let (ty, class) = member_type(ctx, base_fact(ctx, base, state), atom);
    match owner.and_then(Fact::class_site) {
        Some((owner, instance, guess)) => Fact {
            ty,
            class,
            ..Fact::member_on(owner, instance, atom, guess)
        },
        None => Fact::member(atom, ty, class),
    }
}

/// The fact of the nested lookup `base.first.second` (`second` absent for a single field): its last
/// field's value.
fn site_read(
    ctx: &Ctx<'_>,
    base: FieldBase,
    first: u32,
    second: Option<u32>,
    state: &[Fact],
) -> Fact {
    let (ty, class) = member_type(ctx, base_fact(ctx, base, state), first);
    match second {
        Some(second) => {
            let (ty, class) = member_type(ctx, Some(Fact::of_class(ty, class)), second);
            Fact::member(second, ty, class)
        }
        None => Fact::member(first, ty, class),
    }
}

/// The fact of a `new`: the instance its constructor's class makes. Otherwise, in a typed pass, the object
/// it allocated, which replaces a constructor's non-object return.
fn construct_value(ctx: &Ctx<'_>, instruction: WideInstruction, state: &[Fact]) -> Option<Fact> {
    if instruction.op() != crate::bytecode::Op::Construct {
        return None;
    }
    let callee = state
        .get(instruction.register_b().index())
        .copied()
        .unwrap_or(Fact::UNKNOWN);
    match callee.ty.body_index() {
        Some(class) => Some(Fact::instance(class)),
        None => ctx
            .types
            .map(|_| Fact::of(Type::language(crate::ValueType::Object))),
    }
}

/// The fact of a plain global name read, which a write through the global object may reach.
fn global_value(ctx: &Ctx<'_>, instruction: WideInstruction, events: &mut Events) -> Option<Fact> {
    if !is_global_load(instruction) {
        return None;
    }
    let atom = instruction.atom_index();
    events.wild_global |= ctx.scope.is_global_object(atom);
    Some(resolved(ctx, Key::Global(atom)))
}

/// The fact of a closure record, which decodes under its allocation's proof (`Decoder::Literal`), not as
/// an operation.
fn closure_value(instruction: WideInstruction) -> Option<Fact> {
    match Allocation::decode(instruction, &[]) {
        Some((_, Allocation::Closure { function })) => Some(Fact::closure(function)),
        _ => None,
    }
}

/// The fact of an increment, or of a `Binary` record, in a typed pass: each defines its value from its
/// operands' types. A `Binary` record, whatever operation it decodes to (none over a constant operand, a
/// numeric one over registers), is its operator and operands.
fn typed_record_value(ctx: &Ctx<'_>, instruction: WideInstruction, state: &[Fact]) -> Option<Fact> {
    ctx.types?;
    match instruction.op() {
        // An increment defines a Number, or a BigInt off one; `never` off `never`.
        crate::bytecode::Op::IncDec => {
            let source = state[instruction.register_b().index()].ty;
            let ty = if source == Type::NEVER {
                Type::NEVER
            } else if source.is_subtype(Type::NUMBER) {
                Type::NUMBER
            } else {
                Type::NUMBER.join(Type::language(crate::ValueType::BigInt))
            };
            Some(Fact::of(ty))
        }
        crate::bytecode::Op::Binary => Some(binary_value(
            ctx.scope,
            state,
            (instruction.operand_b(), instruction.operand_c()),
            instruction.binary_operator(),
        )),
        _ => None,
    }
}

/// The fact of an operation that moves or loads a value, or else of the one that computes it.
fn operation_value(
    ctx: &Ctx<'_>,
    instruction: WideInstruction,
    operation: Decoded,
    state: &[Fact],
) -> Fact {
    operation
        .and_then(|op| moved_value(ctx, op, state))
        .unwrap_or_else(|| computed_value(ctx, instruction, operation, state))
}

/// The fact of an operation that moves or loads a value, where it does; else `None`.
fn moved_value(ctx: &Ctx<'_>, op: Operation<(), ()>, state: &[Fact]) -> Option<Fact> {
    Some(match op {
        Operation::Move { source, .. }
        | Operation::StoreEnvLocal { source, .. }
        | Operation::StoreLocalPlain { source, .. } => state[source.index()],
        Operation::LoadEnvLocal { slot, .. } | Operation::LoadLocalPlain { slot, .. } => {
            resolved(ctx, ctx.scope.binding(ctx.id, slot))
        }
        Operation::LoadCapture { depth, slot, .. } => ctx
            .scope
            .owner(ctx.id, depth)
            .map_or(Fact::UNKNOWN, |owner| {
                resolved(ctx, ctx.scope.binding(owner, slot))
            }),
        Operation::Allocate {
            allocation: Allocation::Closure { function },
            ..
        } => Fact::closure(function),
        // A function's `this` is the join of the receivers its calls pass (`types::Types::this`).
        Operation::LoadThis { .. } if !ctx.is_root => this_fact(ctx),
        _ => return None,
    })
}

/// The fact of an operation that computes its value: a Number, a Boolean, `undefined`, an element read or
/// a `Binary` over operands its operator reads.
fn computed_value(
    ctx: &Ctx<'_>,
    instruction: WideInstruction,
    operation: Decoded,
    state: &[Fact],
) -> Fact {
    // An indexed read of the array a field holds: the field's element type, or `undefined` for a hole or an
    // index past its length. Its base is an operand (a register or a constant), not a register.
    if ctx.types.is_some() && instruction.op() == crate::bytecode::Op::GetIndex {
        return element_value(ctx, operand_fact(ctx.scope, state, instruction.operand_b()));
    }
    operation
        .and_then(|op| computed_operation(ctx, op, state))
        .unwrap_or(Fact::UNKNOWN)
}

/// The fact of an operation that computes its value, where it does; else `None`.
fn computed_operation(ctx: &Ctx<'_>, op: Operation<(), ()>, state: &[Fact]) -> Option<Fact> {
    Some(match op {
        Operation::Number(number) => number_value(ctx.scope, state, number),
        // The operations whose result is a Boolean, whatever their operands: an equality, a negation, a
        // `typeof` test or an `instanceof`.
        Operation::Equality { .. }
        | Operation::LogicalNot { .. }
        | Operation::TypeofTest { .. }
        | Operation::InstanceOf { .. } => Fact::of(Type::language(crate::ValueType::Boolean)),
        Operation::Void { .. } => Fact::of(Type::language(crate::ValueType::Undefined)),
        Operation::ElementRead { base, .. } => element_value(ctx, state[base.index()]),
        Operation::Binary {
            left,
            right,
            operator,
            ..
        } => binary_value(ctx.scope, state, (left, right), operator),
        _ => return None,
    })
}

/// The fact of an indexed read of `base`: the element type of the field it was read from (`Key::Element`) or
/// `undefined` (a hole, an index past the length); any value off anything else.
fn element_value(ctx: &Ctx<'_>, base: Fact) -> Fact {
    match (base.origin, ctx.types) {
        (Some(Origin::Member(atom) | Origin::MemberOn { atom, .. }), Some(types)) => {
            Fact::of_class(
                types
                    .binding(Key::Element(atom))
                    .join(Type::language(crate::ValueType::Undefined)),
                types.class(Key::Element(atom)),
            )
        }
        _ => Fact::UNKNOWN,
    }
}
