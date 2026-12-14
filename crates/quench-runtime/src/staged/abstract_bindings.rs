//! The bindings of a closed program as abstract store cells: a function's environment slot, shared
//! by every activation of the function (a weak update, as the heap's site cells), and a script's
//! global name. Every access names its binding statically, so the rows' own capture, local and
//! name steps resolve it here: a capture `depth` scopes out is the slot of the function that many
//! `Function::parent` links out, and a root slot the declaration projects is the global it names
//! (`ResidualProgram::root_slot_rule`).

use super::abstract_frame::{AbstractFrame, Slot, constant_word};
use super::abstract_stage::{Abstract, AbstractValue};
use super::{Constant, GlobalName, HostStepFrame, LocalStep};
use crate::bytecode::{Atom, Register, RootSlotRule};
use crate::typed_ir::Type;
use crate::{ResidualProgram, Value};
use std::collections::HashMap;

/// One binding: a function's environment slot, or a script's global name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Binding {
    Slot { owner: u32, slot: u16 },
    Name(Atom),
}

/// What holds a binding before the program's first store to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Initial {
    /// A hoisted function or a binding in its dead zone: no read precedes the first store.
    Nothing,
    /// A `var`, a parameter or an environment slot: `undefined` until stored.
    Undefined,
    /// A name the program does not declare: the host's global, any value.
    Host,
}

/// The program's scope structure, as the solve resolves accesses by it.
#[derive(Default)]
pub struct Scopes {
    parents: Vec<Option<u32>>,
    /// Each function's slots a scope opens in their dead zone (`Function::dead_zone_slots`).
    dead_zones: Vec<crate::bitset::BitSet>,
    root_rules: Vec<RootSlotRule>,
    lexical: Vec<Atom>,
    /// How each atom's global starts, by atom.
    initial: Vec<Initial>,
}

impl Scopes {
    /// The scopes of `program`: each function's parent, the root slots' projections, and how each
    /// name the script declares starts.
    #[cold]
    pub fn of(program: &ResidualProgram) -> Self {
        let parents = (0..program.functions.len())
            .map(|index| program.function(index).parent)
            .collect();
        let dead_zones = (0..program.functions.len())
            .map(|index| program.function(index).dead_zone_slots())
            .collect();
        let Some(root) = program.functions.first().map(|_| program.function(0)) else {
            return Self::default();
        };
        let root_rules = (0..root.local_atoms.len())
            .map(|slot| program.root_slot_rule(slot))
            .collect();
        let mut initial = vec![Initial::Host; program.atoms.len()];
        let declared = [
            (root.global_var_atoms(), Initial::Undefined),
            (root.global_lexical_atoms(), Initial::Nothing),
            (root.global_function_atoms(), Initial::Nothing),
        ];
        for (atoms, start) in declared {
            for &atom in atoms {
                initial[atom as usize] = start;
            }
        }
        Self {
            parents,
            dead_zones,
            root_rules,
            lexical: root.global_lexical_atoms().to_vec(),
            initial,
        }
    }

    /// The binding of `slot` in the environment of `owner`: a root slot's projection where the
    /// declaration makes it a global.
    fn slot(&self, owner: u32, slot: u16) -> Binding {
        let rule = self
            .parents
            .get(owner as usize)
            .copied()
            .flatten()
            .map_or_else(|| self.root_rules.get(usize::from(slot)).copied(), |_| None);
        match rule {
            Some(RootSlotRule::GlobalVar(atom) | RootSlotRule::GlobalLexical(atom)) => {
                Binding::Name(atom)
            }
            _ => Binding::Slot { owner, slot },
        }
    }

    /// The binding a capture of `slot`, `depth` scopes out of `function`, reads.
    fn capture(&self, function: u32, depth: u16) -> Option<u32> {
        (0..=depth).try_fold(function, |at, _| {
            self.parents.get(at as usize).copied().flatten()
        })
    }

    /// How `binding` starts.
    fn initial(&self, binding: Binding) -> Initial {
        match binding {
            Binding::Slot { owner, slot } => match self.dead_zones.get(owner as usize) {
                Some(opened) if opened.contains(usize::from(slot)) => Initial::Nothing,
                _ => Initial::Undefined,
            },
            Binding::Name(atom) => self
                .initial
                .get(atom as usize)
                .copied()
                .unwrap_or(Initial::Host),
        }
    }
}

/// The cells of every binding: the join of every store to it, widened after a few growths.
#[derive(Default)]
pub struct Bindings {
    scopes: Scopes,
    cells: HashMap<Binding, Slot>,
    rounds: crate::dataflow::Widening<Binding>,
    /// The function the solve enters once from its edge, while no call enters it again: its
    /// environment's slots are one instance each, as a script's globals are.
    once: Option<u32>,
}

impl Bindings {
    /// The bindings of `program`, none stored yet.
    #[cold]
    pub fn of(program: &ResidualProgram) -> Self {
        Self {
            scopes: Scopes::of(program),
            ..Self::default()
        }
    }
}

impl Abstract {
    /// Joins `value` into local `slot` of `function`: a parameter an activation binds there.
    #[cold]
    pub(super) fn bind_local(&mut self, function: u32, slot: u16, value: Slot) {
        let binding = self.bindings().scopes.slot(function, slot);
        self.bind(binding, value);
    }

    /// Marks function `entry` as entered once, from the solve's edge (`Bindings::once`).
    pub(super) fn enter_once(&mut self, entry: u32) {
        self.bindings_mut().once = Some(entry);
    }

    /// A call entered `callee`: where it is the function entered once, its activations are no
    /// longer one, and every read that took its slots as one runs again.
    pub(super) fn entered_again(&mut self, callee: u32) {
        if self.bindings().once == Some(callee) {
            self.bindings_mut().once = None;
            self.mark_grown();
        }
    }

    /// Whether the closed host binds no global named `atom` (`Abstract::close_host`).
    fn host_lacks(&self, atom: u32) -> bool {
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
        let stored = self.bindings().cells.get(&binding).copied();
        let start = match self.bindings().scopes.initial(binding) {
            _ if self.escaped() => return Slot::ANY,
            Initial::Host => match binding {
                Binding::Name(atom) => match self.realm_global(atom) {
                    Some(realm) => return realm,
                    // A name the closed host does not bind: a read before a store raises.
                    None if self.host_lacks(atom) => Slot::UNSET,
                    None => return Slot::ANY,
                },
                Binding::Slot { .. } => return Slot::ANY,
            },
            Initial::Nothing => Slot::UNSET,
            Initial::Undefined if initialized && self.single(binding) => Slot::UNSET,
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
        self.mark_grown();
    }
}

impl AbstractFrame {
    /// What `binding` holds where this frame reads it.
    fn read(&self, stage: &mut Abstract, binding: Binding) -> Slot {
        stage.binding(binding, self.stored.contains(&binding))
    }

    /// Stores `value` to `binding`: the program's store, and, for a binding of one instance, a
    /// fact of every path on from here.
    fn store(&mut self, stage: &mut Abstract, binding: Binding, value: Slot) {
        stage.bind(binding, value);
        if stage.single(binding) && !self.stored.contains(&binding) {
            self.stored.push(binding);
        }
    }

    /// The capture `slot`, `depth` scopes out of the running function, as the stage holds it.
    #[cold]
    pub(super) fn capture(&self, stage: &mut Abstract, depth: u16, slot: u16) -> Option<Slot> {
        let owner = stage.bindings().scopes.capture(self.at.0, depth)?;
        let binding = stage.bindings().scopes.slot(owner, slot);
        Some(self.read(stage, binding))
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
            return;
        }
        let binding = stage.bindings().scopes.slot(self.at.0, slot);
        let stored = self.tagged_slot(value);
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
        self.store(stage, binding, stored);
        Some(())
    }

    /// The slot whose tagged word `value` is: the register a row read last, else any type.
    fn tagged_slot(&mut self, value: AbstractValue) -> Slot {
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

impl HostStepFrame<Abstract> for AbstractFrame {
    /// A name step on the binding it names; a `typeof` is a string of the binding's value.
    fn global_name(
        &mut self,
        stage: &mut Abstract,
        name: GlobalName,
        source: Option<Register>,
    ) -> Option<(AbstractValue, Type)> {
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
        stage: &mut Abstract,
        step: super::Protocol,
        [value, object]: [Option<Register>; 2],
    ) -> Option<(AbstractValue, Type)> {
        match step {
            super::Protocol::Class(super::protocol_classes::ClassStep::DefineField {
                atom,
                ..
            }) => {
                stage.define(self.operand(object), atom, self.operand(value));
                answer(Slot::ANY)
            }
            _ => None,
        }
    }

    /// `LoadNameCall` of a global: its binding, called with an `undefined` receiver.
    fn name_call(
        &mut self,
        stage: &mut Abstract,
        atom: u32,
        _site: u16,
    ) -> Option<[(AbstractValue, Type); 2]> {
        let callee = self.read(stage, Binding::Name(atom));
        let this = constant_word(Constant::untyped(Value::UNDEFINED));
        Some([(callee.value, callee.ty), this])
    }

    /// A for-in's read of `base[key]`: any property of `base` (`Abstract::keyed_load`).
    fn enumerated_get(
        &mut self,
        stage: &mut Abstract,
        base: Register,
        key: Register,
    ) -> Option<(AbstractValue, Type)> {
        answer(stage.keyed_load(self.slot(base), self.slot(key)))
    }

    /// A for-in's next key: a key the solve does not know, or the end.
    fn for_in_next(
        &mut self,
        _stage: &mut Abstract,
        _state: Register,
    ) -> Option<(AbstractValue, Type)> {
        answer(Slot::ANY)
    }

    /// ToPropertyKey of `source`: a String or a Symbol, converting an object by code the solve
    /// does not see.
    fn property_key(
        &mut self,
        stage: &mut Abstract,
        source: Register,
    ) -> Option<(AbstractValue, Type)> {
        stage.converted([self.slot(source)]);
        let key =
            Type::language(crate::ValueType::String).join(Type::language(crate::ValueType::Symbol));
        Some((AbstractValue::TOP, key))
    }

    /// A load or store of the running function's own environment slot.
    fn local_step(
        &mut self,
        stage: &mut Abstract,
        step: LocalStep,
        operand: Option<Register>,
    ) -> Option<(AbstractValue, Type)> {
        let at = |slot| stage.bindings().scopes.slot(self.at.0, slot);
        match step {
            LocalStep::Load { slot } => {
                let binding = at(slot);
                answer(self.read(stage, binding))
            }
            LocalStep::Store { slot, .. } => {
                let (binding, value) = (at(slot), self.operand(operand));
                self.store(stage, binding, value);
                answer(value)
            }
            _ => None,
        }
    }
}

/// The frame's capture hooks route here (`Frame::capture_slot`, `Frame::store_capture`).
pub(super) fn read_capture(
    frame: &AbstractFrame,
    stage: &mut Abstract,
    (depth, slot): (u16, u16),
) -> Option<(AbstractValue, Type)> {
    frame.capture(stage, depth, slot).and_then(answer)
}
