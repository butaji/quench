//! Kept `arguments` values, dynamic scope access, and the plain local slots of a function.

#[allow(unused_imports)]
use super::*;

impl Function {
    /// How an activation answers every read of the `arguments` binding from the values it
    /// was passed, if it can: each read loads it into the last argument of the
    /// `CallForwardingArguments` right after, reads its length or an element
    /// (`ArgumentsLength`, `ArgumentGet`), or, for `Passes`, loads the object as a value
    /// where no read of the binding follows (`arguments_passed_last`). Nothing else can
    /// reach the binding: no closure, environment clone, dynamic scope access or promoted
    /// register, and no suspension. An object it later materializes must equal one made on
    /// entry: unmapped, or mapped onto no parameters.
    // HAND-WRITTEN [dispatches per opcode or row]
    // Why: checks the arguments slot and reads only length ops to decide whether mapped arguments can be kept.
    // Delete by: an edge fact minted at publish for the arguments object replaces this per-instruction scan.
    pub fn kept_arguments(&self) -> Option<KeptArguments> {
        let slot = self.arguments_slot?;
        let instructions = self.instructions().collect::<Vec<_>>();
        // A mapped object's elements alias the parameters; its `length` does not, so a body
        // that reads only `arguments.length` cannot observe the mapping.
        let reads_only_length = instructions.iter().all(|instruction| {
            instruction.op() == Op::ArgumentsLength
                || !instruction
                    .addressed_local_slots()
                    .any(|addressed| addressed == slot)
        });
        if self.is_generator
            || self.is_async
            || (self.arguments_alias_parameters() && self.params != 0 && !reads_only_length)
            || self.local_registers.iter().any(|entry| entry.local == slot)
            || self.has_dynamic_scope_access()
        {
            return None;
        }
        let (forwarded, passes) = Self::scan_arguments_uses(&instructions, slot)?;
        if passes.is_empty() {
            return forwarded.then_some(KeptArguments::Forwards);
        }
        self.arguments_passed_last(&instructions, slot, &passes)
            .then_some(KeptArguments::Passes)
    }

    /// The uses of the `arguments` binding in local `slot` among `instructions`: whether a use
    /// forwards or reads the kept values, and the positions of the loads that only pass it on.
    /// `None` when a use can observe the object any other way, or a function captures the
    /// environment.
    pub(super) fn scan_arguments_uses(
        instructions: &[WideInstruction],
        slot: u16,
    ) -> Option<(bool, SmallVec<[usize; 2]>)> {
        let mut forwarded = false;
        let mut passes = SmallVec::<[usize; 2]>::new();
        for (pc, instruction) in instructions.iter().enumerate() {
            if instruction.op().captures_environment() {
                return None;
            }
            if !instruction
                .addressed_local_slots()
                .any(|addressed| addressed == slot)
            {
                continue;
            }
            let loads = instruction.op().loads_frame_local();
            let feeds_forwarding_call = loads
                && instructions.get(pc + 1).is_some_and(|next| {
                    next.op() == Op::CallForwardingArguments
                        && next.call_window().last() == Some(instruction.result_register())
                });
            let reads_kept_values = instruction.op().reads_arguments();
            if feeds_forwarding_call || reads_kept_values {
                forwarded = true;
            } else if loads {
                passes.push(pc);
            } else {
                return None;
            }
        }
        Some((forwarded, passes))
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
        let successors = (!self.handlers.is_empty()).then(|| Successors::of(self, instructions));
        let successors_of = |pc: usize, work: &mut Vec<usize>| match &successors {
            Some(successors) => work.extend(successors.at(pc).map(|(next, _)| next)),
            None => crate::bytecode::for_each_instruction_successor(pc, instructions[pc], |next| {
                work.push(next)
            }),
        };
        let mut reached = crate::bitset::BitSet::new(instructions.len());
        let mut work = Vec::new();
        passes
            .iter()
            .for_each(|&pass| successors_of(pass, &mut work));
        while let Some(pc) = work.pop() {
            let Some(instruction) = instructions.get(pc) else {
                continue;
            };
            if !reached.insert(pc) {
                continue;
            }
            if addresses_local_slot(instruction, slot) {
                return false;
            }
            successors_of(pc, &mut work);
        }
        true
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

    // HAND-WRITTEN [dispatches per opcode or row]
    // Why: selects ResolveName and call-with-eval ops by hand to decide whether the body resolves a dynamic scope.
    // Delete by: a reads query on the staged row (staged/effects.rs) answers the dynamic scope question instead.
    #[inline]
    pub(super) fn derive_dynamic_scope_access(&self) -> bool {
        // Only these ops resolve a dynamic scope: the scan decodes no other.
        dynamic_scope_access_in(
            self,
            self.instructions_of(|op| op == Op::ResolveName || op.is_call_with_eval_flags()),
        )
    }

    /// Whether the body enters a `with` statement, whose by-name loads may denote
    /// any enclosing function's binding. `is_with_enter` recognizes the atom id of
    /// [`WITH_ENTER_BINDING`] in the owning program's atom table.
    #[inline]
    pub(crate) fn contains_with_statement(&self, is_with_enter: impl Fn(usize) -> bool) -> bool {
        self.instructions_of(Op::is_throwing_name_load)
            .any(|instruction| usize::try_from(instruction.atom_index()).is_ok_and(&is_with_enter))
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
    #[inline(always)]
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
                || self.is_generator
                || self.is_async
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
