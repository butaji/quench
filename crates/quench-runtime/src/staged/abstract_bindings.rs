//! The bindings of a closed program as abstract store cells: a function's environment slot, shared
//! by every activation of the function (a weak update, as the heap's site cells), and a script's
//! global name. Every access names its binding statically, so the rows' own capture, local and
//! name steps resolve it here: a capture `depth` scopes out is the slot of the function that many
//! `Function::parent` links out, and a root slot the declaration projects is the global it names
//! (`ResidualProgram::root_slot_rule`).

use crate::staged::abstract_half::AbstractHalf;
use super::abstract_program::Location;
use super::abstract_frame::{AbstractFrame, Effect, Slot, constant_word};
use super::abstract_stage::{Abstract, AbstractValue};
use super::{Constant, GlobalName, HostStepFrame, LocalStep};
use crate::bytecode::{Atom, Register};
use crate::typed_ir::Type;
use crate::{ResidualProgram, Value};
use std::collections::HashMap;

/// One binding: a function's environment slot, or a script's global name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Binding {
    Slot { owner: u32, slot: u16 },
    Name(Atom),
}

/// A cell with one address on every path to a read. Its contents still
/// come from the shared store, including all later writes through aliases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    Binding(Binding),
    /// This activation wrote its own slot on every path to the read.
    /// The fact expires at a call boundary, including recursive calls.
    Local(u16),
    /// The executing closure captured an already initialized slot.
    Captured(Binding),
    Field(super::abstract_stage::Site, Atom),
}

impl Stored {
    /// Calls inherit their caller's facts in order, interspersed with
    /// activation-local cells. Skip the subsequence already witnessed.
    /// Unmatched cells still require a full membership test because two
    /// paths can initialize the same cells in different orders.
    pub(super) fn unchecked_suffix<'a>(mut required: &'a [Self], available: &[Self]) -> &'a [Self] {
        for cell in available {
            let Some((first, rest)) = required.split_first() else { break };
            if cell == first {
                required = rest;
            }
        }
        required
    }

    /// Intersection is unchanged when the incoming path retains every
    /// guarantee. No sorting or temporary set is needed on this path.
    pub(super) fn intersect(known: &mut Vec<Self>, incoming: &[Self]) -> bool {
        if Self::unchecked_suffix(known, incoming).is_empty() {
            return false;
        }
        let before = known.len();
        known.retain(|cell| incoming.contains(cell));
        known.len() != before
    }

    /// Only cells with the same identity in caller and callee can carry
    /// definite initialization across a synchronous call in either direction.
    /// Field reads recheck singleton ownership, escape and possible deletion.
    pub(super) fn shared(cells: &[Self]) -> impl Iterator<Item = Self> + '_ {
        cells.iter().copied().filter(|cell| match cell {
            Self::Binding(_) | Self::Field(..) => true,
            Self::Local(_) | Self::Captured(_) => false,
        })
    }
}

mod activations;
mod scopes;
pub use scopes::Scopes;
use scopes::Initial;

/// The cells of every binding: the join of every store to it, widened after a few growths.
#[derive(Default)]
pub struct Bindings {
    scopes: Scopes,
    cells: HashMap<Binding, Slot>,
    rounds: crate::dataflow::Widening<Binding>,
    /// The function the solve enters once from its edge, while no call enters it again: its
    /// environment's slots are one instance each, as a script's globals are.
    pub(super) once: Option<u32>,
    bodies: Vec<activations::Body>,
}

impl Bindings {
    /// The bindings of `program`, none stored yet.
    #[cold]
    pub fn of(program: &ResidualProgram) -> Self {
        Self {
            scopes: Scopes::of(program),
            bodies: (0..program.functions.len()).map(|_| activations::Body::default()).collect(),
            ..Self::default()
        }
    }
}

impl Abstract {
    /// Capture reads can refer to ancestors outside the entry's call graph.
    pub(super) fn prepare_scope(&mut self, program: &ResidualProgram, index: usize) {
        let external = self.bindings().once == Some(index as u32);
        self.bindings_mut().scopes.prepare(program, index, external);
    }

    /// Final contents of an environment parameter across all activations
    /// and writes. External and mapped arguments have no such proof.
    pub fn captured_parameter(&self, owner: u32, slot: u16) -> Option<Slot> {
        let binding = self.bindings().scopes.slot(owner, slot);
        if self.bindings_escaped() || !matches!(self.bindings().scopes.initial(binding), Initial::Parameter) {
            return None;
        }
        self.bindings().cells.get(&binding).copied()
    }

    /// Joins `value` into local `slot` of `function`: a parameter an activation binds there.
    #[cold]
    pub(super) fn bind_local(&mut self, function: u32, slot: u16, value: Slot) {
        let binding = self.bindings().scopes.slot(function, slot);
        self.bind(binding, value);
    }

    /// Whether the closed host binds no global named `atom` (`Abstract::close_host`).
    pub(super) fn host_lacks(&self, atom: u32) -> bool {
        let (Some(names), Some(name)) = (&self.host_names, self.objects.names.get(atom as usize))
        else {
            return false;
        };
        names.binary_search_by(|known| (**known).cmp(&**name)).is_err()
    }

    /// Whether `binding` has one instance: a script's global, or a slot of the function entered
    /// once. A store to such a binding is the store every later read on its path reads.
    fn single(&self, binding: Binding) -> bool {
        match binding {
            Binding::Name(_) => true,
            Binding::Slot { owner, .. } => self.bindings().once == Some(owner),
        }
    }

    /// What `binding` may hold where a read finds it, `initialized` where every path to the read
    /// stored it first: its start joined with every store to it (only the stores where
    /// `initialized`, since no read then sees its start); any value once a step the stage does not run may have
    /// written it.
    #[cold]
    fn binding(&mut self, binding: Binding, initialized: bool) -> Slot {
        self.watch(Location::Binding(binding));
        let stored = self.bindings().cells.get(&binding).copied();
        let initial = self.bindings().scopes.initial(binding);
        // A global name is a property of the global object, which a record write reaches too.
        if self.bindings_escaped() || (self.escaped() && matches!(binding, Binding::Name(_))) {
            return Slot::ANY;
        }
        let start = match initial {
            Initial::Host => match binding {
                Binding::Name(atom) => match self.realm_global(atom) {
                    Some(realm) => realm,
                    // A name the closed host does not bind: a read before a store raises.
                    None if self.host_lacks(atom) => Slot::UNSET,
                    None => return Slot::ANY,
                },
                Binding::Slot { .. } => return Slot::ANY,
            },
            Initial::Nothing | Initial::Parameter => Slot::UNSET,
            Initial::Undefined if initialized => Slot::UNSET,
            Initial::Undefined => {
                let (value, ty) = constant_word(Constant::untyped(Value::UNDEFINED));
                Slot { value, ty }
            }
        };
        stored.map_or(start, |stored| start.join(self, stored))
    }

    /// Joins `value` into `binding`: the program's store, so a growth re-runs its readers.
    #[cold]
    fn bind(&mut self, binding: Binding, value: Slot) {
        let old = self
            .bindings()
            .cells
            .get(&binding)
            .copied()
            .unwrap_or(Slot::UNSET);
        let mut new = old.join(self, value);
        if new == old {
            return;
        }
        if self.bindings_mut().rounds.visit(binding) {
            new = new.widened(old);
        }
        self.bindings_mut().cells.insert(binding, new);
        self.changed(Location::Binding(binding));
    }
}

impl AbstractFrame {
    /// What `binding` holds where this frame reads it.
    fn read(&self, stage: &mut Abstract, binding: Binding) -> Slot {
        let initialized = if stage.single(binding) {
            self.stored.contains(&Stored::Binding(binding))
        } else {
            match binding {
                Binding::Slot { owner, slot } if owner == self.at.0 => {
                    self.stored.contains(&Stored::Local(slot))
                }
                Binding::Slot { .. } | Binding::Name(_) => self.stored.contains(&Stored::Captured(binding)),
            }
        };
        stage.binding(binding, initialized)
    }

    /// Writes join the shared store. A definite store also rules out
    /// the initial value for this activation, even on repeated entries.
    fn store(&mut self, stage: &mut Abstract, binding: Binding, value: Slot) {
        stage.bind(binding, value);
        if stage.single(binding) {
            self.remember(Stored::Binding(binding));
        } else if let Binding::Slot { owner, slot } = binding && owner == self.at.0 {
            self.remember(Stored::Local(slot));
        }
    }

    pub(super) fn remember(&mut self, cell: Stored) {
        if !self.stored.contains(&cell) {
            self.stored.push(cell);
        }
    }

    /// Only a binding with one instance has a program-wide address. Record the
    /// value the row actually transferred, before any successor joins.
    fn environment_access(&mut self, stage: &Abstract, binding: Binding, value: Slot, write: bool) {
        if let Binding::Slot { slot, .. } = binding
            && stage.single(binding)
        {
            self.effect = Some(Effect::Environment { slot, value, write });
        }
    }

    /// The capture `slot`, `depth` scopes out of the running function, as the stage holds it.
    #[cold]
    pub(super) fn capture(&mut self, stage: &mut Abstract, depth: u16, slot: u16) -> Option<Slot> {
        let owner = stage.bindings().scopes.capture(self.at.0, depth)?;
        let binding = stage.bindings().scopes.slot(owner, slot);
        let value = self.read(stage, binding);
        self.environment_access(stage, binding, value, false);
        Some(value)
    }

    /// The running function's local `slot`: its binding, as an environment slot's is (one cell
    /// for every activation; a root's local is its global).
    #[cold]
    pub(super) fn local(&self, stage: &mut Abstract, slot: u16) -> Slot {
        let binding = stage.bindings().scopes.slot(self.at.0, slot);
        self.read(stage, binding)
    }

    /// Stores `value` to the running function's local `slot`.
    #[cold]
    pub(super) fn local_store(&mut self, stage: &mut Abstract, slot: u16, value: AbstractValue) {
        // A declaration's hole (its dead zone's marker) is no value a read can see: a checked
        // read of it raises.
        if value.word.as_constant() == Some(crate::Value::DELETED.to_bits()) {
            self.effect = Some(Effect::Open(slot));
            return;
        }
        let binding = stage.bindings().scopes.slot(self.at.0, slot);
        let stored = self.tagged_slot(value);
        self.time_copy(stage, stored);
        self.store(stage, binding, stored);
    }

    /// Stores `value` to the capture `slot`, `depth` scopes out of the running function.
    #[cold]
    pub(super) fn capture_store(
        &mut self,
        stage: &mut Abstract,
        (depth, slot): (u16, u16),
        value: AbstractValue,
    ) -> Option<()> {
        let owner = stage.bindings().scopes.capture(self.at.0, depth)?;
        let binding = stage.bindings().scopes.slot(owner, slot);
        let stored = self.tagged_slot(value);
        self.environment_access(stage, binding, stored, true);
        self.store(stage, binding, stored);
        Some(())
    }

    /// The slot whose tagged word `value` is: the register a row read last, else any type.
    pub(super) fn tagged_slot(&mut self, value: AbstractValue) -> Slot {
        match self.tagged.take() {
            Some(slot) if slot.value == value => slot,
            _ => Slot {
                value,
                ty: Type::ANY,
            },
        }
    }

    /// The slot `register` holds, with the type the frame keeps of it.
    fn operand(&self, register: Option<Register>) -> Slot {
        register.map_or(Slot::ANY, |register| {
            self.slots
                .get(usize::from(register))
                .copied()
                .unwrap_or(Slot::ANY)
        })
    }

    /// The binding of the script-top-level declaration `declaration`.
    fn lexical(stage: &Abstract, declaration: u32) -> Option<Binding> {
        let atom = stage.bindings().scopes.lexical.get(declaration as usize)?;
        Some(Binding::Name(*atom))
    }
}

/// A read's answer: the word and type a binding holds.
fn answer(slot: Slot) -> Option<(AbstractValue, Type)> {
    Some((slot.value, slot.ty))
}

impl<T: AbstractHalf> HostStepFrame<T> for AbstractFrame {
    fn call_array(
        &mut self,
        _stage: &mut T,
        site: &super::Invocation,
        array: Register,
    ) -> Option<AbstractValue> {
        self.effect = Some(Effect::Call(*site, Some(array)));
        Some(AbstractValue::TOP)
    }

    /// A name step on the binding it names; a `typeof` is a string of the binding's value.
    fn global_name(
        &mut self,
        stage: &mut T,
        name: GlobalName,
        source: Option<Register>,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        let (binding, store) = match name {
            GlobalName::Load { atom, .. } => (Binding::Name(atom), false),
            GlobalName::Write { atom, .. } => (Binding::Name(atom), true),
            GlobalName::LexicalLoad { declaration, .. } => {
                (Self::lexical(stage, declaration)?, false)
            }
            GlobalName::LexicalStore { declaration, .. } => {
                (Self::lexical(stage, declaration)?, true)
            }
            // `typeof name` reads the name, an unresolvable one as `undefined` where a read raises.
            GlobalName::Typeof { atom, .. } => {
                let read = self.read(stage, Binding::Name(atom));
                return answer(match read == Slot::UNSET {
                    true => super::abstract_objects::undefined(),
                    false => read,
                });
            }
        };
        if !store {
            return answer(self.read(stage, binding));
        }
        let value = self.operand(source);
        self.store(stage, binding, value);
        answer(value)
    }

    /// A field definition is the abstract VM's definition (`Abstract::define`).
    fn protocol(
        &mut self,
        stage: &mut T,
        step: super::Protocol,
        [first, second]: [Option<Register>; 2],
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        match step {
            super::Protocol::Class(class) => match class {
                super::protocol_classes::ClassStep::DefineField { atom, .. } => {
                    stage.define(self.operand(second), atom, self.operand(first));
                    answer(Slot::ANY)
                }
                super::protocol_classes::ClassStep::DefineComputedField { .. }
                | super::protocol_classes::ClassStep::DefinePrivateField { .. }
                | super::protocol_classes::ClassStep::MarkPrivateName { .. }
                | super::protocol_classes::ClassStep::CheckPrivate { .. }
                | super::protocol_classes::ClassStep::PrivateIn { .. }
                | super::protocol_classes::ClassStep::SetFunctionName { .. }
                | super::protocol_classes::ClassStep::SetFunctionNameKey { .. }
                | super::protocol_classes::ClassStep::SetFunctionDebugName { .. }
                | super::protocol_classes::ClassStep::ValidateClassHeritage { .. }
                | super::protocol_classes::ClassStep::SuperCallCheck { .. }
                | super::protocol_classes::ClassStep::InitializeThis { .. }
                | super::protocol_classes::ClassStep::LoadCallee { .. }
                | super::protocol_classes::ClassStep::LoadImportMeta { .. } => None,
            },
            super::Protocol::Literal(literal) => match literal {
                super::protocol_literals::LiteralStep::DefinePropertyRecord { mode, value: source } => {
                    let descriptor = crate::api::DescriptorFields::for_definition(mode, self.slot(source));
                    stage.define_method(self.at.0, self.operand(first), self.operand(second), descriptor)?;
                    self.effect = Some(Effect::Virtual);
                    answer(Slot::ANY)
                }
                super::protocol_literals::LiteralStep::Object { .. }
                | super::protocol_literals::LiteralStep::Array { .. }
                | super::protocol_literals::LiteralStep::ConstArray { .. }
                | super::protocol_literals::LiteralStep::ObjectPair { .. }
                | super::protocol_literals::LiteralStep::ObjectLiteral { .. }
                | super::protocol_literals::LiteralStep::LiteralTemplate { .. }
                | super::protocol_literals::LiteralStep::RegExp { .. }
                | super::protocol_literals::LiteralStep::CacheTemplate { .. }
                | super::protocol_literals::LiteralStep::LoadTemplate { .. }
                | super::protocol_literals::LiteralStep::DefineArrayElement { .. }
                | super::protocol_literals::LiteralStep::CopyDataProperties { .. }
                | super::protocol_literals::LiteralStep::Closure { .. } => None,
            },
            super::Protocol::GetIterator { .. }
            | super::Protocol::ForInStart { .. }
            | super::Protocol::IteratorClose { .. }
            | super::Protocol::AppendArray { .. }
            | super::Protocol::RestView { .. }
            | super::Protocol::ConstantFieldsHeld { .. }
            | super::Protocol::Value(_)
            | super::Protocol::Owned(_)
            | super::Protocol::Wasm(_) => None,
        }
    }

    /// `LoadNameCall` of a global: its binding, called with an `undefined` receiver.
    fn name_call(
        &mut self,
        stage: &mut T,
        atom: u32,
        _site: u16,
    ) -> Option<[(AbstractValue, Type); 2]> {
        let stage = stage.abstract_half();
        let callee = self.read(stage, Binding::Name(atom));
        let this = constant_word(Constant::untyped(Value::UNDEFINED));
        Some([(callee.value, callee.ty), this])
    }

    /// A for-in's read of `base[key]`: any property of `base` (`Abstract::keyed_load`).
    fn enumerated_get(
        &mut self,
        stage: &mut T,
        base: Register,
        key: Register,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        answer(stage.read_key(self.slot(base), self.slot(key), &self.stored).0)
    }

    /// A for-in's next key: a key the solve does not know, or the end.
    fn for_in_next(
        &mut self,
        _stage: &mut T,
        _state: Register,
    ) -> Option<(AbstractValue, Type)> {
        answer(Slot::ANY)
    }

    /// ToPropertyKey of `source`: a String or a Symbol, converting an object by code the solve
    /// does not see.
    fn property_key(
        &mut self,
        stage: &mut T,
        source: Register,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        stage.converted([self.slot(source)]);
        let key =
            Type::language(crate::ValueType::String).join(Type::language(crate::ValueType::Symbol));
        Some((AbstractValue::TOP, key))
    }

    /// A load or store of the running function's own environment slot.
    fn local_step(
        &mut self,
        stage: &mut T,
        step: LocalStep,
        operand: Option<Register>,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        let at = |slot| stage.bindings().scopes.slot(self.at.0, slot);
        match step {
            LocalStep::Load { slot } => {
                let binding = at(slot);
                let value = self.read(stage, binding);
                self.environment_access(stage, binding, value, false);
                answer(value)
            }
            LocalStep::Store { slot, .. } => {
                let (binding, value) = (at(slot), self.operand(operand));
                self.environment_access(stage, binding, value, true);
                self.store(stage, binding, value);
                answer(value)
            }
            LocalStep::ArgumentsLength { .. }
            | LocalStep::Argument { .. }
            | LocalStep::Clone { .. }
            | LocalStep::Read { .. }
            | LocalStep::Assign { .. }
            | LocalStep::Open { .. } => None,
        }
    }
}

/// The frame's capture hooks route here (`Frame::capture_slot`, `Frame::store_capture`).
pub(super) fn read_capture(
    frame: &mut AbstractFrame,
    stage: &mut Abstract,
    (depth, slot): (u16, u16),
) -> Option<(AbstractValue, Type)> {
    frame.capture(stage, depth, slot).and_then(answer)
}
