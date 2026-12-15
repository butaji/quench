//! The bindings and named properties an instruction writes, and the writes the analysis cannot follow.

use super::*;
use crate::bytecode::{Register, Traits};
use crate::staged::Protocol;
use crate::staged::protocol_literals::LiteralStep;

/// Records the bindings `instruction` writes, from the facts before it, and the writes it makes
/// that the analysis cannot follow.
pub(super) fn writes(
    ctx: &Ctx<'_>,
    pc: usize,
    instruction: WideInstruction,
    operation: Decoded,
    state: &[Fact],
    events: &mut Events,
) {
    unfollowed_writes(ctx, instruction, operation, events);
    slot_stores(ctx, pc, operation, state, events);
    global_stores(ctx, pc, operation, state, events);
    member_stores(ctx, instruction, operation, state, events);
}

/// Records a write of `fact` to `key` at `pc`; a store before the parameters end binds an argument.
pub(super) fn write(
    ctx: &Ctx<'_>,
    pc: usize,
    stable: bool,
    events: &mut Events,
    key: Key,
    fact: Fact,
) {
    let fact = if !stable && pc < ctx.parameter_end {
        Fact::UNKNOWN
    } else {
        fact
    };
    events.writes.push((key, fact));
}

/// Marks the writes the analysis cannot follow: name operations other than plain loads and
/// global stores (`with`, `delete`, sloppy declarations), and writes through a computed key, which may name a global or an element of an arguments object.
fn unfollowed_writes(
    ctx: &Ctx<'_>,
    instruction: WideInstruction,
    operation: Decoded,
    events: &mut Events,
) {
    let traits = instruction.op().traits();
    let global_store = operation.is_some_and(|op| op.as_global_write().is_some());
    if traits.has(Traits::NAME_OPERATION)
        && !traits.has(Traits::NAME_LOAD)
        && !traits.has(Traits::ENVIRONMENT_CLONE)
        && !global_store
    {
        events.wild_global = true;
        events.wild_owner = true;
    }
    let Some(op) = operation else { return };
    match op {
        Operation::ElementWrite { .. }
        | Operation::IndexWrite { .. }
        | Operation::IndexSetHelper { .. }
        | Operation::Delete { .. } => events.wild_global = true,
        Operation::LoadThis { .. } if ctx.is_root => events.wild_global = true,
        _ => {}
    }
}

/// Records the stores into a frame or environment slot, or a capture, that `operation` makes, with the facts
/// they store.
fn slot_stores(ctx: &Ctx<'_>, pc: usize, operation: Decoded, state: &[Fact], events: &mut Events) {
    let Some(op) = operation else { return };
    match op {
        // A captured or global binding is no parameter: a store of it stays as the flow proves
        // it even in the prologue, where a register store may be overwritten by an argument.
        Operation::StoreEnvLocal { source, slot, .. } => write(
            ctx,
            pc,
            true,
            events,
            ctx.scope.binding(ctx.id, slot),
            state[usize::from(source)],
        ),
        Operation::StoreLocalPlain { source, slot, .. } => write(
            ctx,
            pc,
            false,
            events,
            ctx.scope.binding(ctx.id, slot),
            state[usize::from(source)],
        ),
        Operation::StoreCapture {
            source,
            depth,
            slot,
        } => capture_store(ctx, pc, (source, depth, slot), state, events),
        Operation::IncDecLocal { local, .. } => write(
            ctx,
            pc,
            true,
            events,
            ctx.scope.binding(ctx.id, local),
            Fact::UNKNOWN,
        ),
        _ => {}
    }
}

/// Records a store to the capture `slot`, `depth` scopes out, of `source`: the binding of the scope that owns
/// it. Where no scope owns it, the write may reach any binding.
fn capture_store(
    ctx: &Ctx<'_>,
    pc: usize,
    (source, depth, slot): (Register, u16, u16),
    state: &[Fact],
    events: &mut Events,
) {
    match ctx.scope.owner(ctx.id, depth) {
        Some(owner) => write(
            ctx,
            pc,
            true,
            events,
            ctx.scope.binding(owner, slot),
            state[usize::from(source)],
        ),
        None => {
            events.wild_global = true;
            events.wild_owner = true;
        }
    }
}

/// Records the stores into a global binding, and the field stores that write their name as a global.
fn global_stores(
    ctx: &Ctx<'_>,
    pc: usize,
    operation: Decoded,
    state: &[Fact],
    events: &mut Events,
) {
    let Some(op) = operation else { return };
    match op {
        Operation::GlobalWrite { source, atom, .. } => write(
            ctx,
            pc,
            true,
            events,
            Key::Global(atom),
            state[usize::from(source)],
        ),
        Operation::SetField { atom, .. }
        | Operation::StoreField { atom, .. }
        | Operation::FieldStoreMiss { atom, .. }
        | Operation::FieldAdd { atom, .. } => {
            write(ctx, pc, true, events, Key::Global(atom), Fact::UNKNOWN)
        }
        _ => {}
    }
}

/// Records the named property stores `instruction` makes (`Key::Member`), with the facts they store; a store
/// through a key that is no Number may name any property (`Events::wild_member`).
fn member_stores(
    ctx: &Ctx<'_>,
    instruction: WideInstruction,
    operation: Decoded,
    state: &[Fact],
    events: &mut Events,
) {
    class_definition_store(instruction, operation, state, events);
    element_store(instruction, state, events);
    match operation {
        Some(op) => operation_member_stores(ctx, instruction, op, state, events),
        None => unnamed_member_store(instruction, events),
    }
}

/// The named property stores of an operation that decodes to one (`member_stores`).
fn operation_member_stores(
    ctx: &Ctx<'_>,
    instruction: WideInstruction,
    op: Operation<(), ()>,
    state: &[Fact],
    events: &mut Events,
) {
    match op {
        Operation::SetField {
            value, base, atom, ..
        } => set_field_store(ctx, value, base, atom, state, events),
        Operation::StoreField { atom, .. }
        | Operation::FieldStoreMiss { atom, .. }
        | Operation::FieldAdd { atom, .. } => events.writes.push((Key::Member(atom), Fact::UNKNOWN)),
        Operation::ElementWrite { key, .. } if !state[usize::from(key)].is_number() => {
            events.wild_member = true
        }
        Operation::IndexWrite { .. } | Operation::IndexSetHelper { .. } | Operation::Delete { .. } => {
            events.wild_member = true
        }
        _ => unnamed_member_store(instruction, events),
    }
}

/// The store a field-store instruction makes when it decodes to no operation that names its property:
/// a write of the atom it holds (`Key::Member`).
fn unnamed_member_store(instruction: WideInstruction, events: &mut Events) {
    if instruction.op().is_field_store() {
        events
            .writes
            .push((Key::Member(instruction.atom_index()), Fact::UNKNOWN));
    }
}

/// The named property a `DefinePropertyRecord` writes into a class's own object (`Key::MemberOn`), where the
/// target's class site is known and the key names an atom.
fn class_definition_store(
    instruction: WideInstruction,
    operation: Decoded,
    state: &[Fact],
    events: &mut Events,
) {
    if let Some(Protocol::Literal(LiteralStep::DefinePropertyRecord { value, .. })) =
        operation.and_then(Operation::as_protocol).map(|protocol| protocol.step)
    {
        let target = state[usize::from(instruction.register_b())];
        let key = state[usize::from(instruction.register_c())];
        if let (Some(atom), Some((class, instance, false))) = (key.atom_key(), target.class_site())
        {
            events.writes.push((
                Key::MemberOn {
                    class,
                    instance,
                    atom,
                },
                state[usize::from(value)],
            ));
        }
    }
}

/// An indexed store (`SetIndex a=value b=base c=key`) into the array a field holds joins the field's element
/// type (`Key::Element`), whatever form it decodes to.
fn element_store(instruction: WideInstruction, state: &[Fact], events: &mut Events) {
    if matches!(instruction.op().class(), crate::bytecode::Class::SetIndex)
        && let Some(Origin::Member(atom) | Origin::MemberOn { atom, .. }) =
            state[usize::from(instruction.register_b())].origin
    {
        events.writes.push((
            Key::Element(atom),
            state[usize::from(instruction.register_a())],
        ));
    }
}

/// The store of `base.atom = value`: the named property (`Key::Member`), which a prototype's method or a class's
/// own field (`Key::MemberOn`) also writes when its owner is one of those.
fn set_field_store(
    ctx: &Ctx<'_>,
    value: Register,
    base: Option<Register>,
    atom: u32,
    state: &[Fact],
    events: &mut Events,
) {
    events
        .writes
        .push((Key::Member(atom), state[usize::from(value)]));
    let owner = match base {
        Some(base) => state[usize::from(base)],
        None if !ctx.is_root => this_fact(ctx),
        None => Fact::UNKNOWN,
    };
    if let Some(Origin::Prototype(prototype)) = owner.origin {
        events.prototype_write = Some((prototype, atom));
    }
    // A store into an object of a known class (`Fact::class_site`) is that class's own field, as a class
    // body's method is (`DefinePropertyRecord`): a method on its prototype (`C.prototype.m = f`), or a data
    // field of its instances (`this.link = link` in `C`), which a read off an instance of `C` resolves per class.
    if let Some((class, true, _)) = owner.class_site() {
        events.writes.push((
            Key::MemberOn {
                class,
                instance: true,
                atom,
            },
            state[usize::from(value)],
        ));
    }
}
