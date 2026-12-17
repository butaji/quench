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
use crate::bitset::BitSet;
use crate::bytecode::{Atom, Register};
use crate::staged::program_set::ProgramSet;
use crate::typed_ir::Type;
use crate::Value;
use std::collections::HashMap;

/// One binding: a function's environment slot, or a script's global name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Binding {
    Slot { owner: u32, slot: u16 },
    Name(Atom),
}

/// A private field on a call edge. The same fact can be the output of
/// one activation and the input to the next, subject to alias checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArgumentField<T = crate::typed_ir::IntRange> {
    pub(super) site: super::abstract_stage::Site,
    pub(super) atom: Atom,
    pub(super) value: T,
}

impl ArgumentField {
    pub(super) fn into_entry(self) -> Stored {
        Stored::ArgumentField(ArgumentField { site: self.site, atom: self.atom, value: Type::int(self.value) })
    }
}

/// A cell with one address on every path to a read. Its contents still
/// come from the shared store, including all later writes through aliases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    /// The first argument carries one reaching definition into this activation.
    ArgumentField(ArgumentField<Type>),
    /// Entry-only fact about this invocation’s receiver, intersected across calls.
    Receiver(super::abstract_stage::Site, u32),
    /// Entry-only bound on preceding invocations of one method on a fresh receiver.
    CountedReceiver { site: super::abstract_stage::Site, producer: u32, method: Atom, prior: u32, counter_start: Option<i32> },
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


}

/// Transient facts carried from a call site into a direct callee.
/// Most edges carry at most a receiver or a pair of integer fields.
pub(super) type CallOrigins = smallvec::SmallVec<[Stored; 2]>;

mod facts;
pub use facts::StoredFacts;
mod activations;
pub(super) use activations::DirectEdge;
mod host_steps;
mod imports;
mod scopes;
pub use scopes::Scopes;
use scopes::Initial;

impl Bindings {
    /// Every slot a binding holds: what a closure may capture, or an environment cell keeps (`lifetime`).
    pub(in crate::staged) fn bound_slots(&self) -> impl Iterator<Item = Slot> + '_ {
        self.cells.values().copied()
    }
}

/// The cells of every binding: the join of every store to it, widened after a few growths.
#[derive(Default)]
pub struct Bindings {
    scopes: Scopes,
    cells: HashMap<Binding, Slot>,
    /// A prefix store that repeats a fresh activation's default value.
    defaults: HashMap<Binding, u32>,
    /// Dense storage identities, shared by a local and every capture of it.
    addresses: HashMap<Binding, u16>,
    pub(super) homes: HashMap<(u32, u16), ParameterHome>,
    rounds: crate::dataflow::Widening<Binding>,
    /// The functions the solve enters once, while no call enters them again: their environments'
    /// slots are one instance each, as a script's globals are. One per file of a module solve.
    pub(super) once: BitSet,
    bodies: Vec<activations::Body>,
    /// Whether the solve stored to an import binding, which an ES module never does (`Abstract::import_stored`).
    import_stored: bool,
}

impl Bindings {
    /// The bindings of `set`, none stored yet.
    #[cold]
    pub fn of(set: &ProgramSet<'_>) -> Self {
        Self {
            scopes: Scopes::of(set),
            once: BitSet::new(set.function_count()),
            bodies: (0..set.function_count()).map(|_| activations::Body::default()).collect(),
            ..Self::default()
        }
    }
}

impl Abstract {
    /// Capture reads can refer to ancestors outside the entry's call graph.
    pub(super) fn prepare_scope(&mut self, set: &ProgramSet<'_>, index: usize) {
        let external = self.bindings().once.contains(index);
        self.bindings_mut().scopes.prepare(set, index, external);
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

    /// All actual arguments and writes to this binding, across activations,
    /// must agree. Use the integer range so a floating -0 never becomes 0.
    pub(super) fn parameter_constant(&self, owner: u32, slot: u16) -> Option<Value> {
        if !self.closed() || self.escaped() {
            return None;
        }
        let value = self.captured_parameter(owner, slot)?;
        let range = value.ty.int_range()?;
        (range.min == range.max).then_some(Value::integer(i32::try_from(range.min).ok()?))
    }

    /// Joins `value` into local `slot` of `function`: a parameter an activation binds there.
    #[cold]
    pub(super) fn bind_local(&mut self, function: u32, slot: u16, value: Slot) {
        let binding = self.bindings().scopes.slot(function, slot);
        self.bind(binding, value, None);
    }

    /// Whether the closed host binds no global named `atom` (`Abstract::close_host`).
    pub(super) fn host_lacks(&self, atom: Atom) -> bool {
        let (Some(names), Some(name)) = (&self.host_names, self.objects.names.get(atom.index()))
        else {
            return false;
        };
        // Host enumeration covers own keys. An ECMAScript global can also
        // resolve a name through Object.prototype, unlike a bare host.
        (self.bare.is_some() || !crate::vm::native_rows::object_prototype_has(name))
            && names.binary_search_by(|known| (**known).cmp(&**name)).is_err()
    }

    /// Whether `binding` has one instance: a script's global, or a slot of the function entered
    /// once. A store to such a binding is the store every later read on its path reads.
    fn single(&self, binding: Binding) -> bool {
        match binding {
            Binding::Name(_) => true,
            Binding::Slot { owner, .. } => self.bindings().once.contains(owner as usize),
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
        // A global name is a property of the global object, which a record write reaches too. A name
        // the closed host lacks and the program never stores is reached only by environment storage:
        // guest code of a closed program is the program's own, whose stores the solve already sees.
        if self.unseen_write(binding, stored.is_some()) {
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

    /// Whether a step the stage does not run may have written `binding`.
    fn unseen_write(&self, binding: Binding, stored: bool) -> bool {
        match binding {
            Binding::Name(atom) if !stored && self.host_lacks(atom) => self.environment_escaped(),
            Binding::Name(_) => self.escaped(),
            Binding::Slot { .. } => self.bindings_escaped(),
        }
    }

    /// Joins `value` into `binding`: the program's store, so a growth re-runs its readers.
    #[cold]
    fn bind(&mut self, binding: Binding, value: Slot, pc: Option<u32>) {
        // An explicit undefined cannot change a fresh slot's initial value.
        if matches!(binding, Binding::Slot { .. }) && !value.ty.is_subtype(Type::UNDEFINED) {
            self.record_writer(Location::Binding(binding), pc);
        }
        self.leak([value]);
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
        // The weak store includes future writes. Before the first write
        // a fresh slot can hold only its language-defined initial value.
        if !stage.bindings_escaped()
            && stage.bindings().scopes.initial(binding) == Initial::Undefined
            && stage.precedes_write(Location::Binding(binding), self.at.1)
        {
            stage.watch(Location::Binding(binding));
            return super::abstract_objects::undefined();
        }
        stage.binding(binding, initialized)
    }

    /// A fresh slot already holds undefined. Its first explicit nil
    /// contributes only the initial value, which definite writes kill.
    /// If a new path discovers a prior store, or a closure can write the
    /// binding, restore nil to the shared cell and wake all its readers.
    fn default_store(&self, stage: &mut Abstract, binding: Binding, value: Slot) -> bool {
        let Binding::Slot { owner, .. } = binding else { return false };
        let pc = self.at.1;
        let nil = value.ty == Type::language(crate::ValueType::Undefined);
        if let Some(&first) = stage.bindings().defaults.get(&binding) {
            return self.repeated_default_store(stage, binding, owner, first, nil);
        }
        if !self.may_start_default(stage, binding, owner, nil) {
            return false;
        }
        stage.bindings_mut().defaults.insert(binding, pc);
        true
    }

    /// A store to a binding whose undefined default was recorded at `first`: a store of the same
    /// activation keeps the default, and any other ends it (the binding is then `undefined`).
    fn repeated_default_store(&self, stage: &mut Abstract, binding: Binding, owner: u32, first: u32, nil: bool) -> bool {
        let (source, pc) = self.at;
        if source == owner && pc > first {
            return false;
        }
        if source == owner && pc == first && nil {
            return true;
        }
        stage.bindings_mut().defaults.remove(&binding);
        stage.bind(binding, super::abstract_objects::undefined(), None);
        false
    }

    /// Whether a store of undefined to `binding` may start its default: an undefined store in its
    /// owner's activation, to a binding no store or initial value has yet made otherwise.
    fn may_start_default(&self, stage: &Abstract, binding: Binding, owner: u32, nil: bool) -> bool {
        let (source, pc) = self.at;
        nil && source == owner
            && stage.allocated_per_activation(owner, pc)
            && !stage.bindings().cells.contains_key(&binding)
            && stage.bindings().scopes.initial(binding) == Initial::Undefined
    }

    /// Writes join the shared store. A definite store also rules out
    /// the initial value for this activation, even on repeated entries.
    fn store(&mut self, stage: &mut Abstract, binding: Binding, value: Slot) {
        if self.default_store(stage, binding, value) {
            return;
        }
        stage.bind(binding, value, Some(self.at.1));
        if stage.single(binding) {
            self.remember(Stored::Binding(binding));
        } else if let Binding::Slot { owner, slot } = binding && owner == self.at.0 {
            self.remember(Stored::Local(slot));
        }
    }

    pub(super) fn remember(&mut self, cell: Stored) {
        if !self.stored.contains(&cell) {
            self.stored.extend([cell]);
        }
    }

    /// Only a binding with one instance has a program-wide address. Record the
    /// value the row actually transferred, before any successor joins.
    fn environment_access(&mut self, stage: &mut Abstract, binding: Binding, value: Slot, write: bool) {
        let Binding::Slot { owner, slot } = binding else { return };
        if !write && let Some(constant) = stage.parameter_constant(owner, slot) {
            self.effect = Some(Effect::Constant(constant));
            return;
        }
        if !stage.single(binding) && !stage.allocated_once(owner, 0) {
            return;
        }
        let Some(slot) = stage.binding_address(binding) else { return };
        self.effect = Some(Effect::Environment { slot, value, write });
    }

    /// The capture `slot`, `depth` scopes out of the running function, as the stage holds it.
    #[cold]
    pub(super) fn capture(&mut self, stage: &mut Abstract, depth: u16, slot: u16) -> Option<Slot> {
        let owner = stage.bindings().scopes.capture(self.at.0, depth)?.raw();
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

    /// The running function's local `slot` as an operand or a plain load reads it: as `local`.
    #[cold]
    pub(super) fn local_read(&mut self, stage: &mut Abstract, slot: u16) -> Slot {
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
        stage.import_store(self.at.0, slot);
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
        let owner = stage.bindings().scopes.capture(self.at.0, depth)?.raw();
        let binding = stage.bindings().scopes.slot(owner, slot);
        let stored = self.tagged_slot(value);
        stage.import_store(owner, slot);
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
                .get(register.index())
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


/// The frame's capture hooks route here (`Frame::capture_slot`, `Frame::store_capture`).
pub(super) fn read_capture(
    frame: &mut AbstractFrame,
    stage: &mut Abstract,
    (depth, slot): (u16, u16),
) -> Option<(AbstractValue, Type)> {
    frame.capture(stage, depth, slot).and_then(answer)
}

/// Placement of a lexical argument after all reachable reads are known.
#[derive(Clone, Copy)]
pub(super) enum ParameterHome {
    /// No row addresses this binding. Its argument is still evaluated.
    Unused,
    Register(Register),
    Cell(u16),
}

impl Abstract {
    pub(super) fn binding_address(&mut self, binding: Binding) -> Option<u16> {
        let addresses = &mut self.bindings_mut().addresses;
        let next = addresses.len();
        match addresses.entry(binding) {
            std::collections::hash_map::Entry::Occupied(cell) => Some(*cell.get()),
            std::collections::hash_map::Entry::Vacant(cell) => Some(*cell.insert(next.try_into().ok()?)),
        }
    }

    /// Inspect a definitely initialized, unique capture before visiting its
    /// load. The ordinary binding read registers the same invalidation edge.
    pub(super) fn initialized_capture(
        &mut self, source: u32, depth: u16, slot: u16, stored: &[Stored],
    ) -> Option<Slot> {
        let owner = self.capture_owner(source, depth)?;
        let binding = self.bindings().scopes.slot(owner, slot);
        if !self.single(binding) || !stored.contains(&Stored::Binding(binding)) { return None }
        Some(self.binding(binding, true))
    }

    pub(super) fn capture_owner(&self, source: u32, depth: u16) -> Option<u32> {
        self.bindings().scopes.capture(source, depth).map(|atom| atom.raw())
    }
}
