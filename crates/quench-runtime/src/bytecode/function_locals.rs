//! Local slots, declared atoms, and the activation bindings a function reads.

use super::*;
use quench_stack::lazy::Block;
use std::convert::Infallible;

/// The set of `atoms`, one bit per atom.
fn atom_set(atoms: &[Atom]) -> crate::bitset::BitSet {
    let mut set = crate::bitset::BitSet::default();
    for atom in atoms {
        set.insert_growing(atom.index());
    }
    set
}

impl Function {
    /// Reusing an activation is observable while its call is protected by a handler.
    /// A terminal return may skip its following Return instruction without being a
    /// proper tail call: the caller must still catch the callee's abrupt completion.
    #[inline]
    pub(crate) fn permits_js_tail_call_at(&self, pc: u32) -> bool {
        self.strict && !self.kind.in_class_initializer() && self.handler_at(pc).is_none()
    }

    #[inline]
    pub fn handler_at(&self, pc: u32) -> Option<Handler> {
        self.handlers
            .iter()
            .find(|handler| pc >= handler.start && pc < handler.end)
            .copied()
    }

    #[inline]
    pub fn promoted_register(&self, local: u16) -> Option<Register> {
        self.local_registers
            .binary_search_by_key(&local, |entry| entry.local)
            .ok()
            .map(|index| self.local_registers[index].register)
    }

    /// How many leading parameters live in registers in place, parameter `k` in register `k`,
    /// where every promoted local is such a parameter (and none is a rest parameter, whose
    /// array its frame makes): the layout a function that makes closures gets for the
    /// parameters none of them names (`Compiler::promoted_local_plan`'s `parameters_only`).
    /// An environment activation fills those registers as a call fills a plain activation's
    /// (`call_environment::EnvironmentPassed::in_registers`). 0 for any other layout.
    pub fn parameters_promoted_in_place(&self) -> u16 {
        let in_place = self
            .local_registers
            .iter()
            .enumerate()
            .all(|(index, entry)| {
                usize::from(entry.local) == index
                    && entry.register.index() == index
                    && entry.local < self.params
                    && !(self.rest && entry.local + 1 == self.params)
            });
        if in_place {
            u16::try_from(self.local_registers.len()).unwrap_or(0)
        } else {
            0
        }
    }

    /// Whether the instruction at `pc` returns `register`. A call is in tail position only
    /// when the instruction after it returns that call's own result.
    /// Whether its rest parameter is read only by `RestGet`, `RestLength` and `CallRest`
    /// (`compile::rest_reads`): an entry that keeps the values passed leaves the rest
    /// register `undefined` and makes no array.
    /// Derived once (`LazyFlag::RestView`): every frame entry of a rest function asks.
    #[inline]
    pub fn rest_view(&self) -> bool {
        self.rest
            && self.lazy_flag(LazyFlag::RestView, || {
                self.instructions_of(Op::reads_rest_values).next().is_some()
            })
    }

    #[inline]
    pub(crate) fn has_restricted_legacy_caller_access(&self) -> bool {
        self.strict || !self.kind.constructible() || self.kind.is_class_constructor()
    }

    #[inline]
    pub(crate) fn arguments_are_mapped(&self) -> bool {
        !self.kind.is_arrow() && !self.strict && self.simple_parameters
    }

    /// Whether the `arguments` object's indices alias the parameters: a mapped object
    /// whose mapping some write could observe (`unaliased_arguments`).
    #[inline]
    pub fn arguments_alias_parameters(&self) -> bool {
        self.arguments_are_mapped() && !self.unaliased_arguments
    }

    /// Parameters copied directly from argument positions, before any rest array.
    #[inline]
    pub(crate) fn fixed_parameters(&self) -> usize {
        usize::from(self.params) - usize::from(self.rest)
    }

    /// Parameters an activation binds into frame locals.
    #[inline]
    pub(crate) const fn local_parameter_count(&self) -> u16 {
        if self.parameter_registers.is_some() {
            0
        } else {
            self.params
        }
    }

    #[inline]
    pub(crate) fn plain_local_context_is_safe(&self) -> bool {
        self.plain_local_context_ineligibility().is_none()
    }

    pub(crate) fn plain_local_context_ineligibility(
        &self,
    ) -> Option<PlainLocalContextIneligibility> {
        let selective = self.selective_capture_slots.is_some();
        // A root's locals are its script's global bindings, unless it is a module body whose
        // activation splits (only a module body's may): then its uncaptured locals are its own.
        if self.parent.is_none() && !selective {
            return Some(PlainLocalContextIneligibility::RootFunction);
        }
        let legacy_op = |op: Op| op.makes_closure() || op.addresses_env_local();
        let has_legacy_environment_access = !selective
            && (self
                .code
                .iter()
                .any(|instruction| legacy_op(instruction.op()))
                || self
                    .wide
                    .iter()
                    .any(|instruction| legacy_op(instruction.op())));
        if has_legacy_environment_access {
            return Some(PlainLocalContextIneligibility::LegacyCaptureLayout);
        }
        let has_dynamic_name_resolution = self
            .code
            .iter()
            .any(|instruction| self.widened(*instruction).resolves_dynamic_scope())
            || self
                .wide
                .iter()
                .any(|instruction| instruction.resolves_dynamic_scope());
        has_dynamic_name_resolution.then_some(PlainLocalContextIneligibility::DynamicNameResolution)
    }

    /// Which local slots are plain: read and written only through the frame's local array,
    /// with no environment, mapped-argument or dynamic-scope observer, and no read inside a
    /// temporal dead zone (`initialization`). Compilation specializes these slots'
    /// operations, validation re-derives the same proof, and the interpreter memoizes it in
    /// `plain_locals` to read plain local operands directly.
    #[inline]
    pub(crate) fn plain_local_slots(
        &self,
        superinstructions: &[Superinstruction],
    ) -> crate::bitset::BitSet {
        self.plain_local_slots_in(superinstructions, &initialization::FlowCell::default())
    }

    /// `plain_local_slots` over the shared control-flow blocks `flow` (`initialization::FlowCell`).
    pub(crate) fn plain_local_slots_in(
        &self,
        superinstructions: &[Superinstruction],
        flow: &initialization::FlowCell,
    ) -> crate::bitset::BitSet {
        let locals = usize::from(self.locals);
        if !self.plain_local_context_is_safe() {
            return crate::bitset::BitSet::new(locals);
        }
        let plain =
            crate::bitset::BitSet::from_fn(locals, |slot| self.plain_local_slot_is_safe(slot));
        let opened = self.dead_zone_slots();
        let dead_zone = crate::bitset::BitSet::from_fn(locals, |slot| {
            plain.contains(slot) && opened.contains(slot)
        });
        let initialized = initialization::initialized_before_reads(
            self,
            superinstructions,
            &dead_zone,
            &Default::default(),
            flow,
        );
        crate::bitset::BitSet::from_fn(locals, |slot| {
            plain.contains(slot) && (!dead_zone.contains(slot) || initialized.contains(slot))
        })
    }

    /// The local slots a scope opens in their dead zone (`InitializeTdz`): the `let`, `const` and
    /// class bindings, which no read sees before their declaration stores them.
    pub(crate) fn dead_zone_slots(&self) -> crate::bitset::BitSet {
        let mut dead_zone = crate::bitset::BitSet::new(usize::from(self.locals));
        for instruction in self.instructions_of(|op| op == Op::InitializeTdz) {
            dead_zone.insert(instruction.local_slot());
        }
        dead_zone
    }

    pub(super) fn declared_atoms(&self) -> &DeclaredAtomSets {
        let Ok(sets) = self.caches().declared_atom_sets.demand(self);
        sets
    }

    /// The first local slot named `atom`: one probe in a function with many locals, where a
    /// scan per global write made a script of N declarations cost N^2.
    pub(crate) fn local_slot(&self, atom: Atom) -> Option<usize> {
        if self.local_atoms.len() <= LOCAL_SLOT_SCAN {
            return self
                .local_atoms
                .iter()
                .position(|candidate| *candidate == atom);
        }
        let slots = self.declared_atoms().local_slots.as_ref()?;
        let index = slots.binary_search_by_key(&atom, |(name, _)| *name).ok()?;
        Some(slots[index].1 as usize)
    }

    /// The declaration kinds of local `slot`'s name (none for a slot outside the function): one
    /// read of the function's per-slot table, which a global binding's every read asks.
    #[inline]
    pub(crate) fn slot_declaration(&self, slot: usize) -> SlotDeclaration {
        self.declared_atoms()
            .slots
            .get(slot)
            .copied()
            .unwrap_or_default()
    }

    /// Whether `atom` is among `global_lexical_atoms`.
    #[inline]
    pub(crate) fn declares_global_lexical(&self, atom: Atom) -> bool {
        let atoms: &[Atom] = self.global_lexical_atoms();
        if atoms.len() <= LOCAL_SLOT_SCAN {
            return atoms.contains(&atom);
        }
        self.declared_atoms().global_lexical.contains(atom.index())
    }

    /// Whether `atom` is among `global_var_atoms`.
    #[inline]
    pub(crate) fn declares_global_var(&self, atom: Atom) -> bool {
        let atoms: &[Atom] = self.global_var_atoms();
        if atoms.len() <= LOCAL_SLOT_SCAN {
            return atoms.contains(&atom);
        }
        self.declared_atoms().global_var.contains(atom.index())
    }

    /// Whether `atom` is among `global_immutable_atoms`.
    #[inline]
    pub(crate) fn declares_global_immutable(&self, atom: Atom) -> bool {
        let atoms: &[Atom] = self.global_immutable_atoms();
        if atoms.len() <= LOCAL_SLOT_SCAN {
            return atoms.contains(&atom);
        }
        self.declared_atoms()
            .global_immutable
            .contains(atom.index())
    }

    /// Whether `atom` is among `environment_atoms`.
    #[inline]
    pub(crate) fn declares_environment_atom(&self, atom: Atom) -> bool {
        let atoms: &[Atom] = &self.environment_atoms[..];
        if atoms.len() <= LOCAL_SLOT_SCAN {
            return atoms.contains(&atom);
        }
        self.declared_atoms().environment.contains(atom.index())
    }

    /// Whether anything can read an activation's implicit `new.target` and lexical-this
    /// bindings: by-name resolution or direct eval in the body, closures or cloned scopes
    /// that can capture the activation, `with` scopes, and constructors, initializers,
    /// generators or async bodies whose `this` or activation outlives ordinary dispatch.
    /// Otherwise the frame's own `this` is authoritative and the bindings are never read.
    /// By-name loads of source names resolve only their own atom; the implicit `this` and
    /// `new.target` bindings are reachable by name only through engine-internal atoms.
    /// Whether the activation's implicit `this` and `new.target` bindings can be read: by
    /// its own name lookups (`activation_binding_reads`) or by an arrow function it makes,
    /// which inherits them. Any other closure has its own. `functions` is the owning
    /// program's table.
    #[inline]
    pub fn activation_bindings_observable(&self, tables: &impl FactTables) -> bool {
        self.lazy_flag(LazyFlag::ActivationBindings, || {
            self.derive_activation_bindings_observable(tables)
        })
    }

    /// Whether the activation's own reads or the arrows it makes read its implicit bindings
    /// (`activation_bindings_observable` counts every arrow it makes): an arrow chain that reads
    /// none (`arrow_chain_reads_implicit_bindings`), as `xs.map(x => x * 2)` does, needs no
    /// `this` kept for it.
    /// `arrow_chain_reads_implicit_bindings` of this function, `id` of `code`, cached.
    #[inline]
    pub fn arrow_reads_implicit_bindings(&self, code: &ResidualProgram, id: u32) -> bool {
        self.lazy_flag(LazyFlag::ArrowReads, || {
            arrow_chain_reads_implicit_bindings(code, id)
        })
    }

    pub fn maker_bindings_read(&self, code: &ResidualProgram) -> bool {
        self.lazy_flag(LazyFlag::MakerBindings, || {
            self.activation_binding_reads(code)
                || self.instructions_of(Op::makes_closure).any(|instruction| {
                    let id = instruction.closure_function_index();
                    code.function_is_arrow(id as usize)
                        .is_none_or(|is_arrow| is_arrow)
                        && arrow_chain_reads_implicit_bindings(code, id)
                })
        })
    }

    pub(super) fn derive_activation_bindings_observable(&self, tables: &impl FactTables) -> bool {
        self.activation_binding_reads(tables)
            || self.instructions_of(Op::makes_closure).any(|instruction| {
                tables
                    .function_is_arrow(instruction.closure_function_index() as usize)
                    .is_none_or(|is_arrow| is_arrow)
            })
    }

    /// Whether an arrow the body makes reads an implicit binding of the activation, `this` among them
    /// (`arrow_chain_reads_implicit_bindings`): such an arrow resolves `this` through its environment,
    /// which a lane window's `this` word does not reach.
    pub fn makes_arrows_reading_implicit_bindings(&self, tables: &ResidualProgram) -> bool {
        self.instructions_of(|op| op == Op::MakeClosure)
            .any(|instruction| {
                arrow_chain_reads_implicit_bindings(tables, instruction.closure_function_index())
            })
    }

    /// Whether a construction's environment window misses a binding the activation observes: the
    /// window binds `this` alone (`window_environment`), so the body's own implicit reads beside
    /// its class kind (`binding_reads_beside_class`), or an arrow it makes that reads another
    /// (`arrow_chain_reads_bindings_beside_this`), as `new.target`, need a frame.
    pub fn construct_reads_bindings_beside_this(&self, tables: &ResidualProgram) -> bool {
        self.binding_reads_beside_class(tables)
            || self
                .instructions_of(|op| op == Op::MakeClosure)
                .any(|instruction| {
                    arrow_chain_reads_bindings_beside_this(
                        tables,
                        instruction.closure_function_index(),
                    )
                })
    }

    /// `construct_reads_bindings_beside_this` for a construction whose `new.target` the activation
    /// answers itself (`activation_new_target`: the callee of a `new`). The body's own reads of
    /// `new.target` need no frame; an arrow's still do, as its closure's environment holds none.
    pub fn construct_reads_bindings_beside_new_target(&self, tables: &ResidualProgram) -> bool {
        self.kind.is_async()
            || self.kind.is_generator()
            || self.evals_in_scope()
            || self
                .instructions_of(|op| op == Op::CloneEnv)
                .next()
                .is_some()
            || self.reads_implicit_bindings_but(tables, true)
            || self
                .instructions_of(|op| op == Op::MakeClosure)
                .any(|instruction| {
                    arrow_chain_reads_bindings_beside_this(
                        tables,
                        instruction.closure_function_index(),
                    )
                })
    }

    /// Whether the activation itself may read its implicit bindings through a name or scope
    /// operation, or must keep them for its kind of activation.
    #[inline]
    pub(super) fn activation_binding_reads(&self, tables: &impl FactTables) -> bool {
        self.kind.is_class_constructor() || self.binding_reads_beside_class(tables)
    }

    /// `activation_binding_reads` but for a class constructor's own kind: a base class
    /// constructor's body that reaches none of its implicit bindings (`new.target`, `super`
    /// and the like read hidden names) needs none to run frameless when constructed.
    #[inline]
    pub(super) fn binding_reads_beside_class(&self, tables: &impl FactTables) -> bool {
        self.kind.is_async() || self.kind.is_generator() || self.body_binding_reads(tables)
    }

    /// `binding_reads_beside_class` but for a suspendable kind's own: what the body itself
    /// reads. A non-suspending async body reaching none runs as an ordinary one would
    /// (`CallPlan::settles_in_loop`), its promise held by its call.
    #[inline]
    pub(super) fn body_binding_reads(&self, tables: &impl FactTables) -> bool {
        self.body_binding_reads_beside_clones(tables)
            || self
                .instructions_of(|op| op == Op::CloneEnv)
                .next()
                .is_some()
    }

    /// `body_binding_reads` but for the iteration copies of its environment (`CloneEnv`),
    /// which share the implicit bindings the environment holds rather than read them: an
    /// environment activation's window keeps those its closures may observe in the
    /// environment it makes (`window_environment`), which a copy shares as a frame's does.
    #[inline]
    pub(super) fn body_binding_reads_beside_clones(&self, tables: &impl FactTables) -> bool {
        self.evals_in_scope() || self.reads_implicit_bindings(tables)
    }

    /// Whether the function runs a direct eval, which declares `var`s in its variable
    /// environment and reads its scope by name, or records binding sites, the lexical scope
    /// its closures and evals resolve names in.
    #[inline]
    pub(crate) fn evals_in_scope(&self) -> bool {
        self.lazy_flag(LazyFlag::EvalsInScope, || self.derive_evals_in_scope())
    }

    #[inline]
    pub(super) fn derive_evals_in_scope(&self) -> bool {
        !self.binding_sites.is_empty()
            || self
                .instructions_of(Op::is_call_with_eval_flags)
                .any(|instruction| instruction.direct_eval() || instruction.parameter_eval())
    }

    /// The implicit bindings (`new.target`, `super`, the home object, a derived constructor's
    /// `this`) the body reads by a hidden name or a scope operation, which a window activation
    /// leaves to the frame it becomes: not those of a direct eval, which its record serves.
    pub(super) fn reads_implicit_bindings(&self, tables: &impl FactTables) -> bool {
        self.reads_implicit_bindings_but(tables, false)
    }

    /// `reads_implicit_bindings`, where `new_target_answered` leaves out the body's reads of
    /// `new.target` (`activation_new_target` answers them for a construction).
    fn reads_implicit_bindings_but(
        &self,
        tables: &impl FactTables,
        new_target_answered: bool,
    ) -> bool {
        self.kind.derived()
            // A field initializer or static block keeps its instance's implicit bindings; an
            // arrow inside one (also `class_initializer`) binds none of its own.
            || self.kind.class_initializer()
            || self.instance_initializer().is_some()
            || self.inherited_with_scope
            || self
                .instructions_of(name_bindings::may_read_binding)
                .any(|instruction| reads_implicit_binding(instruction, tables, new_target_answered))
            // A direct eval beside names resolved through a scope may declare dynamic bindings, which only
            // a frame (or a suspended record) keeps: the scope's other names the window's handlers serve.
            || self.evals_in_scope() && self.instructions_of(Op::reads_scope_binding).next().is_some()
    }
}

/// Whether one instruction reads an implicit binding that the function's own frame must supply:
/// a hidden name other than `new.target` once that is answered, or an implicit binding update.
fn reads_implicit_binding(
    instruction: WideInstruction,
    tables: &impl FactTables,
    new_target_answered: bool,
) -> bool {
    let reads_hidden = name_bindings::reads_hidden_name(instruction, tables)
        && !(new_target_answered && name_bindings::names_new_target(instruction, tables));
    reads_hidden
        || instruction.op().updates_implicit_binding()
            && !crate::staged::strict_reference_step(instruction)
}

/// A function's declared atom sets, derived on its first call (`Function::declared_atoms`).
pub(crate) struct DeclaredAtoms;

impl Block for DeclaredAtoms {
    type Source = ();
    type Ready = Box<DeclaredAtomSets>;
    type Ctx<'c> = &'c Function;
    type Error = Infallible;

    fn materialize((): &(), function: &Function) -> Result<Self::Ready, Infallible> {
        Ok({
            let global_lexical = atom_set(function.global_lexical_atoms());
            let global_var = atom_set(function.global_var_atoms());
            let global_immutable = atom_set(function.global_immutable_atoms());
            let slots = function
                .local_atoms
                .iter()
                .map(|atom| SlotDeclaration {
                    global_var: global_var.contains(atom.index()),
                    global_lexical: global_lexical.contains(atom.index()),
                    global_immutable: global_immutable.contains(atom.index()),
                })
                .collect();
            Box::new(DeclaredAtomSets {
                global_lexical,
                global_var,
                global_immutable,
                environment: atom_set(&function.environment_atoms),
                slots,
                local_slots: (function.local_atoms.len() > LOCAL_SLOT_SCAN).then(|| {
                    let mut slots: Vec<(Atom, u32)> = function
                        .local_atoms
                        .iter()
                        .enumerate()
                        .map(|(slot, atom)| (*atom, slot as u32))
                        .collect();
                    slots.sort_unstable();
                    slots.dedup_by_key(|(atom, _)| *atom);
                    slots.into_boxed_slice()
                }),
            })
        })
    }
}
