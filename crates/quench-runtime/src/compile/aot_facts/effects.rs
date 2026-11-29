//! What one instruction does to a function's register facts, and to the bindings it writes.

use super::host::Hosts;
use super::fields::{base_fact, element_value, member_array, member_type, prototype_base, this_fact};
use super::numbers::{binary_value, number_value};
use super::scope::Scope;
use super::value::{Class, Fact, FixedArray, Key, Origin, PrototypeBase};
use crate::bytecode::{Traits, WideInstruction};
use crate::typed_ir::Type;
use crate::staged::protocol_literals::LiteralStep;
use crate::staged::{Allocation, DecodeContext, Operation, Protocol};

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
    /// The builtin globals and methods the closed world knows (`Hosts`).
    pub(super) hosts: &'a Hosts,
    /// The bindings whose one write stores a constant (`Fact::constant`), for an array's length.
    pub(super) constants: &'a std::collections::BTreeMap<Key, f64>,
}

/// What an instruction does beyond its registers: the bindings it writes, and whether it makes
/// writes the analysis cannot follow.
#[derive(Default)]
pub(super) struct Events {
    pub(super) writes: Vec<(Key, Fact)>,
    pub(super) wild_global: bool,
    pub(super) wild_owner: bool,
    /// Whether a store through a key the analysis cannot name may write a named property.
    pub(super) wild_member: bool,
    /// The named property a store writes into a function's `prototype` (`Origin::Prototype`).
    pub(super) prototype_write: Option<(PrototypeBase, u32)>,
}

/// The staged operation of `instruction`, with no constants or sites resolved.
pub(super) fn decoded(instruction: WideInstruction) -> Option<Operation<(), ()>> {
    Operation::<(), ()>::decode_completed(instruction, DecodeContext::EMPTY)
        .or_else(|| Operation::<(), ()>::decode_literal_completed_with(instruction, None, ()))
        .map(|(operation, _)| operation)
}

/// Applies `instruction` at `pc` to `state`, the facts before it, and returns its binding effects.
pub(super) fn step(ctx: &Ctx<'_>, pc: usize, instruction: WideInstruction, state: &mut [Fact]) -> Events {
    let mut events = Events::default();
    let operation = decoded(instruction);
    // A typed pass reads each value through the program's tables (`Ctx::decode`): an operator with a constant
    // operand decodes only with them.
    let typed_operation = match ctx.types {
        Some(_) => Operation::<(), ()>::decode_completed(instruction, ctx.decode).map(|(operation, _)| operation).or(operation),
        None => operation,
    };
    let mut value = value_of(ctx, instruction, typed_operation, state, &mut events, pc);
    // A call whose callees the solve knows returns the join of their returns (`types::Types::call`).
    if let Some(types) = ctx.types && let Some(ty) = types.call(ctx.id, pc as u32) {
        value = Fact::of_class(ty, types.call_class(ctx.id, pc as u32));
    }
    // A return, or an operation whose result completes the frame, writes the function's result.
    if instruction.op().is_return() {
        events.writes.push((Key::Return(ctx.id), state[usize::from(instruction.register_a())]));
    } else if instruction.returns_from_frame() {
        events.writes.push((Key::Return(ctx.id), value));
    }
    // A numeric operation that stores its result into a local writes that slot with the value.
    if let Some(local) = instruction.numeric_local_target() {
        write(ctx, pc, true, &mut events, Key::Slot { owner: ctx.id, slot: local }, value);
    }
    writes(ctx, pc, instruction, operation, state, &mut events);
    let defined = instruction.defined_register();
    for register in instruction.written_registers() {
        state[usize::from(register)] = if Some(register) == defined { value } else { Fact::UNKNOWN };
    }
    events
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
        || Fact { ty: ctx.types.map_or(Type::ANY, |types| types.binding(key)), origin: Some(Origin::Binding(key)),
            class: ctx.types.map_or(Class::Many, |types| types.class(key)), constant: ctx.constants.get(&key).copied(),
            array: ctx.types.and_then(|types| types.stored_array(key)), ..Fact::UNKNOWN },
        Fact::closure)
}

/// The fact of the value `instruction` defines, read from the facts before it.
fn value_of(
    ctx: &Ctx<'_>,
    instruction: WideInstruction,
    operation: Option<Operation<(), ()>>,
    state: &[Fact],
    events: &mut Events,
    pc: usize,
) -> Fact {
    constant_value(ctx, instruction)
        .or_else(|| field_value(ctx, instruction, state))
        .or_else(|| array_value(ctx, operation, state, events, pc))
        .or_else(|| construct_value(ctx, instruction, state, pc))
        .unwrap_or_else(|| record_value(ctx, instruction, operation, state, events))
}

/// The fact of a constant load: its atom, its immediate type, or its Number.
fn constant_value(ctx: &Ctx<'_>, instruction: WideInstruction) -> Option<Fact> {
    let (_, index) = Operation::<(), ()>::decode_constant_load(instruction)?;
    if let Some(atom) = ctx.scope.constant_atoms.get(index).copied().flatten() { return Some(Fact::atom(atom)); }
    if let Some(ty) = ctx.scope.immediates.get(index).copied().flatten() { return Some(Fact::of(ty)); }
    Some(ctx.scope.constants.get(index).copied().flatten().map_or(Fact::UNKNOWN, Fact::number))
}

/// The fact of a named field read: the field's value, or a nested lookup's last field.
fn field_value(ctx: &Ctx<'_>, instruction: WideInstruction, state: &[Fact]) -> Option<Fact> {
    if !matches!(instruction.op().class(), crate::bytecode::Class::GetField)
        || (instruction.result_flags() & !crate::bytecode::SET_THIS_REGISTER != 0 && !instruction.returns_from_frame())
    {
        return None;
    }
    match instruction.field_lookup()? {
        crate::bytecode::FieldLookup::Atom { atom, base, .. } => {
            let owner = base.register_index().map(|register| state[usize::from(register)]);
            // `F.prototype`: the object a function's methods are stored on, off a closure (the class's
            // prototype) or a binding the census resolves to one.
            if ctx.scope.prototype == Some(atom) && let Some(prototype) = owner.and_then(prototype_base) {
                return Some(Fact::from(Origin::Prototype(prototype)));
            }
            let owner_fact = base_fact(ctx, base, state);
            let (ty, class) = member_type(ctx, owner_fact, atom);
            let array = member_array(ctx, owner_fact, atom);
            Some(match owner.and_then(Fact::class_site) {
                Some((owner, instance, guess)) => Fact { ty, class, ..Fact::member_on(owner, instance, atom, guess) }.with_array(array),
                None => Fact::member(atom, ty, class).with_array(array),
            })
        }
        crate::bytecode::FieldLookup::Site(index) => {
            let (base, first, second) = ctx.scope.site_paths.get(index).copied().flatten()?;
            let owner = base_fact(ctx, base, state);
            let (ty, class) = member_type(ctx, owner, first);
            Some(match second {
                Some(second) => {
                    let owner = Some(Fact::of_class(ty, class));
                    let (ty, class) = member_type(ctx, owner, second);
                    Fact::member(second, ty, class).with_array(member_array(ctx, owner, second))
                }
                None => Fact::member(first, ty, class).with_array(member_array(ctx, owner, first)),
            })
        }
    }
}

/// The fact of an array allocation: its length, and the elements its literal's registers define.
fn array_value(ctx: &Ctx<'_>, operation: Option<Operation<(), ()>>, state: &[Fact], events: &mut Events, pc: usize) -> Option<Fact> {
    let Some(Operation::Allocate { allocation, .. }) = operation else { return None };
    let length = match allocation {
        Allocation::Array { length, .. } => Some(length),
        Allocation::ArrayOf { elements } => u32::try_from(elements.registers().len()).ok(),
        Allocation::ConstArray { count, .. } => Some(u32::from(count)),
        _ => return None,
    }?;
    let site = Key::Array { function: ctx.id, pc: pc as u32 };
    // A literal's registers are its element stores: they join the array site's elements.
    if let Allocation::ArrayOf { elements } = allocation {
        for register in elements.registers() { events.writes.push((site, state[usize::from(*register)])); }
    }
    let fact = Fact::array(ctx.id, pc as u32, Some(length));
    // The site's element type and class the solve found ride on the array value, so a parameter or
    // field it flows through keeps them.
    Some(match ctx.types.and_then(|types| types.array(site)) {
        Some(array) => fact.with_array(Some(FixedArray { element: array.element, length: Some(length), class: array.class })),
        None => fact,
    })
}

/// The fact of a construction: an instance of a program class, or a known host value.
fn construct_value(ctx: &Ctx<'_>, instruction: WideInstruction, state: &[Fact], pc: usize) -> Option<Fact> {
    if instruction.op() != crate::bytecode::Op::Construct { return None; }
    let invocation = crate::staged::Invocation::of(instruction, ctx.decode);
    let callee = match invocation.map(|invocation| invocation.callee) {
        Some(crate::staged::Callee::Register(register)) => state[usize::from(register)],
        Some(crate::staged::Callee::Known(function)) => Fact::closure(u32::from(function)),
        _ => Fact::UNKNOWN,
    };
    if let Some(class) = callee.ty.body_index() { return Some(Fact::instance(class)); }
    if let (Some(Origin::Binding(Key::Global(atom))), Some(invocation)) = (callee.origin, invocation)
        && let Some(op) = ctx.hosts.construct(atom)
    {
        if op == super::host::HostOp::Array {
            let length = invocation.arguments.registers(ctx.records).next()
                .and_then(|register| state[usize::from(register)].constant)
                .and_then(|value| (value >= 0.0 && value.fract() == 0.0 && value <= u32::MAX as f64).then_some(value as u32));
            return Some(Fact::array(ctx.id, pc as u32, length));
        }
        return Some(Fact::host(op));
    }
    // `new` defines an object whatever it constructs: a constructor's non-object return is replaced by the object it allocated.
    ctx.types.is_some().then(|| Fact::of(Type::language(crate::ValueType::Object)))
}

/// The fact of a record that is no field, array or construction: a global load, a closure, a
/// numeric record, or a staged operation.
fn record_value(ctx: &Ctx<'_>, instruction: WideInstruction, operation: Option<Operation<(), ()>>, state: &[Fact], events: &mut Events) -> Fact {
    if is_global_load(instruction) {
        let atom = instruction.atom_index();
        events.wild_global |= ctx.scope.is_global_object(atom);
        return resolved(ctx, Key::Global(atom));
    }
    // A closure record decodes under its allocation's proof (`Decoder::Literal`), not as an operation.
    if let Some((_, Allocation::Closure { function })) = Allocation::decode(instruction, &[]) {
        return Fact::closure(function);
    }
    if ctx.types.is_some() && instruction.op() == crate::bytecode::Op::IncDec {
        let source = state[usize::from(instruction.register_b())].ty;
        return Fact::of(if source == Type::NEVER { Type::NEVER } else if source.is_subtype(Type::NUMBER) { Type::NUMBER } else { Type::NUMBER.join(Type::language(crate::ValueType::BigInt)) });
    }
    if ctx.types.is_some() && instruction.op() == crate::bytecode::Op::Binary {
        return binary_value(ctx.scope, state, (instruction.operand_b(), instruction.operand_c()), instruction.binary_operator());
    }
    operation_value(ctx, instruction, operation, state)
}

/// The fact of the staged operation `instruction` decodes to.
fn operation_value(ctx: &Ctx<'_>, instruction: WideInstruction, operation: Option<Operation<(), ()>>, state: &[Fact]) -> Fact {
    if let Some(fact) = load_value(ctx, operation, state) { return fact; }
    computed_value(ctx, instruction, operation, state)
}

/// The fact of a local, captured or allocated value: a move, a slot load, a capture or a closure.
fn load_value(ctx: &Ctx<'_>, operation: Option<Operation<(), ()>>, state: &[Fact]) -> Option<Fact> {
    Some(match operation? {
        Operation::Move { source, .. } | Operation::StoreEnvLocal { source, .. } | Operation::StoreLocalPlain { source, .. } => state[usize::from(source)],
        Operation::LoadEnvLocal { slot, .. } | Operation::LoadLocalPlain { slot, .. } => resolved(ctx, Key::Slot { owner: ctx.id, slot }),
        Operation::LoadCapture { depth, slot, .. } => ctx.scope.capture_key(ctx.id, depth, slot).map_or(Fact::UNKNOWN, |key| resolved(ctx, key)),
        Operation::Allocate { allocation: Allocation::Closure { function }, .. } => Fact::closure(function),
        // A function's `this` is the join of the receivers its calls pass (`types::Types::this`).
        Operation::LoadThis { .. } if !ctx.is_root => this_fact(ctx),
        _ => return None,
    })
}

/// The fact of a computed value: a Number, a Boolean test, an element read or a `Binary`.
fn computed_value(ctx: &Ctx<'_>, instruction: WideInstruction, operation: Option<Operation<(), ()>>, state: &[Fact]) -> Fact {
    if ctx.types.is_some() && instruction.op() == crate::bytecode::Op::GetIndex {
        return instruction.operand_b().register_index().map_or(Fact::UNKNOWN, |base| element_value(ctx, state[usize::from(base)]));
    }
    match operation {
        Some(Operation::Number(number)) => number_value(ctx.scope, state, number),
        // The operations whose result is a Boolean, whatever their operands: an equality, a negation, a
        // `typeof` test or an `instanceof`.
        Some(Operation::Equality { .. } | Operation::LogicalNot { .. } | Operation::TypeofTest { .. } | Operation::InstanceOf { .. }) =>
            Fact::of(Type::language(crate::ValueType::Boolean)),
        Some(Operation::Void { .. }) => Fact::of(Type::language(crate::ValueType::Undefined)),
        Some(Operation::ElementRead { base, .. }) => element_read(ctx, state[usize::from(base)]),
        Some(Operation::Binary { left, right, operator, .. }) => binary_value(ctx.scope, state, (left, right), operator),
        _ => Fact::UNKNOWN,
    }
}

/// The fact of an indexed read off `base`: its array's element type, where the element stores name one.
fn element_read(ctx: &Ctx<'_>, base: Fact) -> Fact {
    match (base.origin, ctx.types) {
        (Some(Origin::Member(atom) | Origin::MemberOn { atom, .. }), Some(types)) =>
            Fact::of_class(types.binding(Key::Element(atom)).join(Type::language(crate::ValueType::Undefined)), types.class(Key::Element(atom))),
        _ => Fact::UNKNOWN,
    }
}

/// Records the bindings `instruction` writes, from the facts before it, and the writes it makes
/// that the analysis cannot follow.
fn writes(
    ctx: &Ctx<'_>,
    pc: usize,
    instruction: WideInstruction,
    operation: Option<Operation<(), ()>>,
    state: &[Fact],
    events: &mut Events,
) {
    unfollowed_writes(ctx, instruction, operation, events);
    binding_stores(ctx, pc, operation, state, events);
    member_stores(ctx, instruction, operation, state, events);
}

/// Records the named property stores `instruction` makes (`Key::Member`), with the facts they store.
fn member_stores(ctx: &Ctx<'_>, instruction: WideInstruction, operation: Option<Operation<(), ()>>, state: &[Fact], events: &mut Events) {
    define_property_store(instruction, operation, state, events);
    element_stores(instruction, state, events);
    field_stores(ctx, instruction, operation, state, events);
}

/// A literal's `DefinePropertyRecord` into a class's static object or prototype is that class's field.
fn define_property_store(instruction: WideInstruction, operation: Option<Operation<(), ()>>, state: &[Fact], events: &mut Events) {
    if let Some(Operation::Protocol { step: Protocol::Literal(LiteralStep::DefinePropertyRecord { value, .. }), .. }) = operation {
        let target = state[usize::from(instruction.register_b())];
        let key = state[usize::from(instruction.register_c())];
        if let (Some(atom), Some((class, instance, false))) = (key.atom_key(), target.class_site()) {
            events.writes.push((Key::MemberOn { class, instance, atom }, state[usize::from(value)]));
        }
    }
}

/// The element stores of an array literal's definition or an indexed store, keyed by the array.
fn element_stores(instruction: WideInstruction, state: &[Fact], events: &mut Events) {
    if !matches!(instruction.op(), crate::bytecode::Op::DefineArrayElement | crate::bytecode::Op::SetIndex) { return; }
    if let Some(key) = state[usize::from(instruction.register_b())].element_key() {
        events.writes.push((key, state[usize::from(instruction.register_a())]));
    }
}

/// The named field stores: a class's own field (`MemberOn`), or a name whose object is unknown.
fn field_stores(ctx: &Ctx<'_>, instruction: WideInstruction, operation: Option<Operation<(), ()>>, state: &[Fact], events: &mut Events) {
    match operation {
        Some(Operation::SetField { value, atom, base, .. }) => set_field(ctx, atom, value, base, state, events),
        Some(Operation::StoreField { atom, .. } | Operation::FieldStoreMiss { atom, .. } | Operation::FieldAdd { atom, .. }) =>
            events.writes.push((Key::Member(atom), Fact::UNKNOWN)),
        Some(Operation::ElementWrite { key, .. }) if !state[usize::from(key)].is_number() => events.wild_member = true,
        Some(Operation::IndexWrite { .. } | Operation::IndexSetHelper { .. } | Operation::Delete { .. }) => events.wild_member = true,
        _ if instruction.op().is_field_store() && !matches!(operation, Some(Operation::SetField { .. })) =>
            events.writes.push((Key::Member(instruction.atom_index()), Fact::UNKNOWN)),
        _ => {}
    }
}

/// A `SetField`: the name every store joins, and the class's own field where its owner is known.
fn set_field(ctx: &Ctx<'_>, atom: u32, value: u16, base: Option<u16>, state: &[Fact], events: &mut Events) {
    events.writes.push((Key::Member(atom), state[usize::from(value)]));
    let owner = match base { Some(base) => state[usize::from(base)], None if !ctx.is_root => this_fact(ctx), None => Fact::UNKNOWN };
    if let Some(Origin::Prototype(prototype)) = owner.origin { events.prototype_write = Some((prototype, atom)); }
    // A store into a known class is that class's own field, as a class body's method is
    // (`DefinePropertyRecord`): a method on its prototype, or a data field of its instances.
    if let Some((class, true, _)) = owner.class_site() {
        events.writes.push((Key::MemberOn { class, instance: true, atom }, state[usize::from(value)]));
    }
}

/// Marks the writes the analysis cannot follow: name operations other than plain loads and
/// global stores (`with`, `delete`, sloppy declarations), and writes through a computed key, which may name a global or an element of an arguments object.
fn unfollowed_writes(ctx: &Ctx<'_>, instruction: WideInstruction, operation: Option<Operation<(), ()>>, events: &mut Events) {
    let traits = instruction.op().traits();
    let global_store = matches!(operation, Some(Operation::GlobalWrite { .. }));
    if traits.has(Traits::NAME_OPERATION)
        && !traits.has(Traits::NAME_LOAD)
        && !traits.has(Traits::ENVIRONMENT_CLONE)
        && !global_store
    {
        events.wild_global = true;
        events.wild_owner = true;
    }
    match operation {
        // An element store writes the container, not a global name: its class/elements are the
        // element lattice's (`member_stores`, the element keys). A delete of a name may reach a
        // global, so it stays.
        Some(Operation::Delete { .. }) => events.wild_global = true,
        Some(Operation::LoadThis { .. }) if ctx.is_root => events.wild_global = true,
        _ => {}
    }
}

/// Records the binding stores `operation` makes, with the facts they store.
fn binding_stores(ctx: &Ctx<'_>, pc: usize, operation: Option<Operation<(), ()>>, state: &[Fact], events: &mut Events) {
    match operation {
        // A captured or global binding is no parameter: a store of it stays as the flow proves
        // it even in the prologue, where a register store may be overwritten by an argument.
        Some(Operation::StoreEnvLocal { source, slot, .. }) => {
            write(ctx, pc, true, events, Key::Slot { owner: ctx.id, slot }, state[usize::from(source)]);
        }
        // A local store writes the frame's slot with the value the dataflow proves there, the
        // prologue's parameter stores included: their source is the argument register (`entry_facts`).
        Some(Operation::StoreLocalPlain { source, slot, .. }) => {
            write(ctx, pc, true, events, Key::Slot { owner: ctx.id, slot }, state[usize::from(source)]);
        }
        Some(Operation::StoreCapture { source, depth, slot }) => match ctx.scope.owner(ctx.id, depth) {
            Some(owner) => write(ctx, pc, true, events, Key::Slot { owner, slot }, state[usize::from(source)]),
            None => {
                events.wild_global = true;
                events.wild_owner = true;
            }
        },
        Some(Operation::IncDecLocal { local, .. }) => {
            write(ctx, pc, true, events, Key::Slot { owner: ctx.id, slot: local }, Fact::UNKNOWN);
        }
        Some(Operation::GlobalWrite { source, atom, .. }) => {
            write(ctx, pc, true, events, Key::Global(atom), state[usize::from(source)]);
        }
        Some(
            Operation::SetField { atom, .. }
            | Operation::StoreField { atom, .. }
            | Operation::FieldStoreMiss { atom, .. }
            | Operation::FieldAdd { atom, .. },
        ) => write(ctx, pc, true, events, Key::Global(atom), Fact::UNKNOWN),
        _ => {}
    }
}

/// Records a write of `fact` to `key` at `pc`; a store before the parameters end binds an argument.
fn write(ctx: &Ctx<'_>, pc: usize, stable: bool, events: &mut Events, key: Key, fact: Fact) {
    let fact = if !stable && pc < ctx.parameter_end { Fact::UNKNOWN } else { fact };
    events.writes.push((key, fact));
}
