//! Kept `arguments` values, dynamic scope access, and the plain local slots of a function.

use super::control_flow::{Algebra, PcEdges, fold};
use super::*;
use crate::dataflow::{self, Dataflow};

/// Whether a pass reaches an instruction by a path of one or more edges: the fact is set by a pass
/// and carried across every successor, so the pass's own pc is reached only through a cycle.
struct PassReach<'a> {
    passes: &'a [usize],
    edges: PcEdges,
}

impl Dataflow for PassReach<'_> {
    type State = bool;

    fn blocks(&self) -> usize {
        self.edges.blocks()
    }

    fn edges(&self, pc: usize) -> &[usize] {
        self.edges.of_pc(pc)
    }

    fn entry_state(&self, pc: usize) -> Option<bool> {
        (pc == 0).then_some(false)
    }

    fn join(&self, into: &mut bool, incoming: &bool) -> bool {
        let grew = *incoming && !*into;
        *into |= *incoming;
        grew
    }

    fn transfer(&mut self, pc: usize, before: &bool) -> bool {
        *before || self.passes.contains(&pc)
    }
}

/// The uses of one local slot's `arguments` binding, as the fold algebra of `scan_arguments_uses`.
/// A load's use is decided by the instruction after it, so a load is held until the next pc.
struct ArgumentUses {
    slot: u16,
    forwarded: bool,
    passes: SmallVec<[usize; 2]>,
    pending: Option<(usize, WideInstruction)>,
    failed: bool,
}

impl ArgumentUses {
    fn new(slot: u16) -> Self {
        Self {
            slot,
            forwarded: false,
            passes: SmallVec::new(),
            pending: None,
            failed: false,
        }
    }

    /// Decides the held load at `pc - 1`: it forwards when `next` is the call that forwards it.
    fn resolve_pending(&mut self, next: Option<WideInstruction>) {
        if let Some((pc, load)) = self.pending.take() {
            let feeds_forwarding_call = next.is_some_and(|next| {
                next.op() == Op::CallForwardingArguments
                    && next.call_window().last() == Some(load.result_register())
            });
            if feeds_forwarding_call {
                self.forwarded = true;
            } else {
                self.passes.push(pc);
            }
        }
    }
}

impl Algebra for ArgumentUses {
    type Out = Option<ArgumentUses>;

    fn instr(&mut self, pc: usize, instruction: WideInstruction) {
        self.resolve_pending(Some(instruction));
        if self.failed {
            return;
        }
        if instruction.op().captures_environment() {
            self.failed = true;
        } else if instruction
            .addressed_local_slots()
            .any(|addressed| addressed == self.slot)
        {
            self.note_use(pc, instruction);
        }
    }

    fn finish(mut self) -> Option<ArgumentUses> {
        self.resolve_pending(None);
        (!self.failed).then_some(self)
    }
}

impl ArgumentUses {
    /// Records one instruction that addresses the binding.
    fn note_use(&mut self, pc: usize, instruction: WideInstruction) {
        if instruction.op().reads_arguments() {
            self.forwarded = true;
        } else if instruction.op().loads_frame_local() {
            self.pending = Some((pc, instruction));
        } else {
            self.failed = true;
        }
    }
}

impl Function {
    /// How an activation answers every read of the `arguments` binding from the values it
    /// was passed, if it can: each read loads it into the last argument of the
    /// `CallForwardingArguments` right after, reads its length or an element
    /// (`ArgumentsLength`, `ArgumentGet`), or, for `Passes`, loads the object as a value
    /// where no read of the binding follows (`arguments_passed_last`). Nothing else can
    /// reach the binding: no closure, environment clone, dynamic scope access or promoted
    /// register, and no suspension. An object it later materializes must equal one made on
    /// entry: unmapped, or mapped onto no parameters.
    pub fn kept_arguments(&self) -> Option<KeptArguments> {
        let slot = self.arguments_slot?;
        let instructions = self.instructions().collect::<Vec<_>>();
        // A mapped object's elements alias the parameters; its `length` does not, so a body
        // that reads only `arguments.length` cannot observe the mapping.
        let reads_only_length = instructions.iter().all(|instruction| {
            instruction.op().reads_arguments_length()
                || !instruction
                    .addressed_local_slots()
                    .any(|addressed| addressed == slot)
        });
        if self.kind.is_generator()
            || self.kind.is_async()
            || (self.arguments_alias_parameters() && self.params != 0 && !reads_only_length)
            || self.local_registers.iter().any(|entry| entry.local == slot)
            || self.has_dynamic_scope_access()
        {
            return None;
        }
        let (forwarded, passes) = self.scan_arguments_uses(slot)?;
        if passes.is_empty() {
            return forwarded.then_some(KeptArguments::Forwards);
        }
        self.arguments_passed_last(&instructions, slot, &passes)
            .then_some(KeptArguments::Passes)
    }

    /// The uses of the `arguments` binding in local `slot`: whether a use forwards or reads the
    /// kept values, and the positions of the loads that only pass it on. `None` when a use can
    /// observe the object any other way, or a function captures the environment.
    pub(super) fn scan_arguments_uses(&self, slot: u16) -> Option<(bool, SmallVec<[usize; 2]>)> {
        fold(self, ArgumentUses::new(slot)).map(|uses| (uses.forwarded, uses.passes))
    }

    /// Whether no read of the `arguments` binding in local `slot`, `passes` among them, can
    /// follow any of `passes`: the object a pass makes is the binding's last read, so no
    /// later read needs it. A handler's edges are traced too (`Successors`, its target and a
    /// `finally`'s return target from every instruction it covers, the pass included), so a
    /// read in a `catch` or `finally` that may run after a pass answers `false`; one that
    /// runs only before any pass reads the object a materialized frame made on entry, from
    /// the same kept values (one-frame-one-call.md F6 (d)).
    pub(super) fn arguments_passed_last(
        &self,
        instructions: &[WideInstruction],
        slot: u16,
        passes: &[usize],
    ) -> bool {
        let successors = Successors::of(self, instructions);
        let mut flow = PassReach {
            passes,
            edges: PcEdges::of(&successors, instructions.len()),
        };
        let reached = dataflow::solve(&mut flow);
        instructions
            .iter()
            .zip(&reached)
            .all(|(instruction, reached)| {
                !matches!(reached, Some(true)) || !addresses_local_slot(instruction, slot)
            })
    }

    /// Whether the function itself can reach bindings by name at run time: it was created
    /// inside a `with` scope, records by-name lexical sites, resolves names dynamically, or
    /// calls direct eval (also from a parameter scope).
    /// Derived once per function: lane views, capture layouts and name resolution each ask,
    /// and the instruction scan had cost 1.3% of the axios npm scenario's instructions.
    #[inline]
    pub fn has_dynamic_scope_access(&self) -> bool {
        self.lazy_flag(LazyFlag::DynamicScopeAccess, || {
            self.derive_dynamic_scope_access()
        })
    }

    #[inline]
    pub(super) fn derive_dynamic_scope_access(&self) -> bool {
        // Only these ops resolve a dynamic scope: the scan decodes no other.
        dynamic_scope_access_in(
            self,
            self.instructions_of(|op| op.resolves_name() || op.is_call_with_eval_flags()),
        )
    }

    /// Whether the body enters a `with` statement, whose by-name loads may denote
    /// any enclosing function's binding. `is_with_enter` recognizes the atom id of
    /// [`WITH_ENTER_BINDING`] in the owning program's atom table.
    #[inline]
    pub(crate) fn contains_with_statement(&self, is_with_enter: impl Fn(usize) -> bool) -> bool {
        self.instructions_of(Op::is_throwing_name_load)
            .any(|instruction| is_with_enter(instruction.atom_index().index()))
    }

    /// Whether neither this function nor any enclosing one has dynamic scope access or
    /// contains a `with` statement. The compiler then resolved every lexical binding the body
    /// names, so a by-name load in it can only denote a global binding.
    /// `program` holds this function; an enclosing function whose record it has not read yet
    /// is read here.
    #[inline]
    pub fn names_resolve_statically(&self, program: &ResidualProgram) -> bool {
        self.lazy_flag(LazyFlag::StaticNameScope, || {
            self.derive_names_resolve_statically(program)
        })
    }

    #[inline]
    pub(super) fn derive_names_resolve_statically(&self, program: &ResidualProgram) -> bool {
        self.own_names_resolve_statically(program)
            && self.parent.is_none_or(|parent| {
                program
                    .function_get(parent as usize)
                    .is_some_and(|parent| parent.names_resolve_statically(program))
            })
    }

    /// `names_resolve_statically` but for the enclosing functions: this function itself has
    /// no dynamic scope access and contains no `with` statement.
    #[inline]
    pub fn own_names_resolve_statically(&self, tables: &impl FactTables) -> bool {
        !self.has_dynamic_scope_access()
            && !self
                .contains_with_statement(|atom| tables.atom_name(atom) == Some(WITH_ENTER_BINDING))
    }

    /// The memoized `plain_local_slots` projection for this residual's atoms.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn plain_local(&self, tables: &impl FactTables, slot: usize) -> bool {
        let words = self.plain_locals.get_or_init(|| {
            self.plain_local_slots(tables.superinstructions())
                .words()
                .to_vec()
                .into()
        });
        crate::bitset::words_contain(words, slot)
    }

    #[inline]
    pub fn plain_local_slot_is_safe(&self, slot: usize) -> bool {
        self.plain_local_slot_ineligibility(slot).is_none()
    }

    pub(crate) fn plain_local_slot_ineligibility(
        &self,
        slot: usize,
    ) -> Option<PlainLocalSlotIneligibility> {
        if self.local_atoms.get(slot).is_none() {
            return Some(PlainLocalSlotIneligibility::MissingAtom);
        }
        if self.is_self_binding_slot(slot) {
            return Some(PlainLocalSlotIneligibility::SelfBinding);
        }
        if self
            .selective_capture_slots
            .as_ref()
            .is_some_and(|captured| {
                u16::try_from(slot).is_ok_and(|slot| captured.binary_search(&slot).is_ok())
            })
        {
            return Some(PlainLocalSlotIneligibility::Captured);
        }
        if slot < usize::from(self.params)
            && self.arguments_slot.is_some()
            && self.arguments_alias_parameters()
        {
            return Some(PlainLocalSlotIneligibility::MappedArgument);
        }
        None
    }

    #[inline]
    pub fn is_self_binding_slot(&self, slot: usize) -> bool {
        self.self_binding_slot
            .is_some_and(|self_slot| usize::from(self_slot) == slot)
    }

    /// Whether the interpreter's checked local rows answer this function's slots directly: the root
    /// body's bindings are the VM's (`root`), and so are a self-binding slot and mapped arguments,
    /// whose stores the owner step writes through. A function without them keeps its slots in its frame.
    #[inline]
    pub(crate) fn has_plain_locals(&self, root: bool) -> bool {
        !root && self.self_binding_slot.is_none() && !self.arguments_alias_parameters()
    }

    #[inline]
    pub fn local_slot_uses_environment(&self, slot: usize) -> bool {
        match self.selective_capture_slots.as_ref() {
            Some(captured) => {
                u16::try_from(slot).is_ok_and(|slot| captured.binary_search(&slot).is_ok())
            }
            None => self.locals_use_environment(),
        }
    }

    /// Whether a body without a selective layout keeps its locals in an environment: one its
    /// code addresses (`rewrite_all_locals_to_environment`), captures or makes closures over,
    /// a root's, or one a dynamic lookup or suspension reaches. A closure-free body keeps every
    /// local in its frame (`capture_layout`'s early return), read by plain local ops.
    pub(crate) fn locals_use_environment(&self) -> bool {
        self.lazy_flag(LazyFlag::LocalsUseEnvironment, || {
            self.parent.is_none()
                || self.kind.is_generator()
                || self.kind.is_async()
                || self.has_dynamic_scope_access()
                || self.makes_closure()
                || self
                    .instructions_of(|op| op.captures_environment() || op.addresses_env_local())
                    .next()
                    .is_some()
        })
    }

    /// Whether the body makes a closure, in its code or its wide table. Derived once per function.
    #[inline]
    pub fn makes_closure(&self) -> bool {
        self.lazy_flag(LazyFlag::MakesClosure, || {
            makes_closure_in(self.scanned_instructions())
        })
    }
}
