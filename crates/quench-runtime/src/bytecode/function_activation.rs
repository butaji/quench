//! Instructions, loops, suspension, and the window a function’s activation rides.

#[allow(unused_imports)]
use super::*;

impl Function {
    /// This function with `instructions` as its code and `registers` registers: the code of an
    /// inlining unit (N7, `lane_unit::Unit`), whose records a lane view derives as its own. Every
    /// other fact is the function's: its per-PC tables stay the original's, which the unit's
    /// origins map to. `None` where the unit is too long to index.
    pub fn with_unit_code(
        &self,
        instructions: &[WideInstruction],
        registers: u16,
    ) -> Option<Function> {
        let code = (0..instructions.len())
            .map(Instr::wide)
            .collect::<Option<Vec<_>>>()?;
        Some(Function {
            code,
            wide: instructions.to_vec(),
            registers,
            ..self.clone()
        })
    }

    /// Every instruction in fixed-width form.
    #[inline]
    pub fn instructions(&self) -> impl Iterator<Item = WideInstruction> + '_ {
        self.code.iter().map(|&packed| self.widened(packed))
    }

    /// The instruction at `pc` in fixed-width form.
    #[inline]
    pub fn instruction_at(&self, pc: usize) -> WideInstruction {
        self.widened(self.code[pc])
    }

    /// The field site of the nested read (`GetField` of `FieldLookup::Site`) at `pc`, if the
    /// instruction there is one: a frame paused at it calls its last read's getter.
    pub(crate) fn nested_read_site(&self, pc: usize) -> Option<usize> {
        let instruction = self.widened(*self.code.get(pc)?);
        if !matches!(instruction.op(), Op::GetField) {
            return None;
        }
        match instruction.field_lookup()? {
            FieldLookup::Site(site) => Some(site),
            FieldLookup::Atom { .. } => None,
        }
    }

    /// The opcode of the packed instruction `packed` of this function, without decoding its
    /// operands.
    #[inline(always)]
    pub fn op_of(&self, packed: Instr) -> Op {
        if packed.is_wide() {
            self.wide[packed.wide_index()].op()
        } else {
            packed.op()
        }
    }

    /// The fixed-width form of the packed instruction `packed` of this function: the one
    /// decoder of the packed encoding every reader of the code takes.
    #[inline(always)]
    pub fn widened(&self, packed: Instr) -> WideInstruction {
        widen(packed, &self.wide)
    }

    /// Whether a closure environment may hold local `slot`: the selective layout names it or,
    /// without one, the function captures its whole frame by creating closures or reaching its
    /// environment.
    // HAND-WRITTEN [dispatches per opcode or row]
    // Why: matches MakeClosure, LoadEnvLocal and StoreEnvLocal ops itself to decide whether a slot is captured.
    // Delete by: an edge fact of captured slots minted at publish replaces this scan over the instruction list.
    pub fn local_slot_captured(&self, slot: usize) -> bool {
        match &self.selective_capture_slots {
            Some(captured) => {
                u16::try_from(slot).is_ok_and(|slot| captured.binary_search(&slot).is_ok())
            }
            None => self
                .instructions_of(|op| {
                    matches!(op, Op::MakeClosure | Op::LoadEnvLocal | Op::StoreEnvLocal)
                })
                .next()
                .is_some(),
        }
    }

    /// Whether legacy `f.arguments` reads each passed parameter's current frame value, as V8
    /// does for parameters that live only in the frame: no code or closure uses an `arguments`
    /// binding, the parameters are simple, and each is a plain or register-promoted local.
    /// Otherwise the arguments are reflected as passed.
    #[inline]
    pub(crate) fn reflects_live_parameters(&self, tables: &impl FactTables) -> bool {
        self.lazy_flag(LazyFlag::LiveParameters, || {
            self.derive_reflects_live_parameters(tables)
        })
    }

    pub(super) fn derive_reflects_live_parameters(&self, tables: &impl FactTables) -> bool {
        {
            let arguments_used = self.local_atoms.iter().enumerate().any(|(slot, &atom)| {
                usize::try_from(atom).is_ok_and(|atom| tables.atom_name(atom) == Some("arguments"))
                    && (self.local_slot_captured(slot)
                        || self
                            .instructions_of(|op| op.immediate_role() == ImmediateRole::LocalSlot)
                            .any(|instruction| instruction.local_slot() == slot))
            }); // AUDIT(TOD-2540 #36) open work order (do it, then delete this comment; never delete it unfixed): Compare the fixed well-known atom id for arguments, not its string, and read uses_arguments/contains_with the compiler sets.
            self.arguments_slot.is_none()
                && !arguments_used
                && self.simple_parameters
                && !self.rest
                && (0..self.params).all(|parameter| {
                    self.plain_local(tables, usize::from(parameter))
                        || self
                            .local_registers
                            .iter()
                            .any(|entry| entry.local == parameter)
                })
        }
    }

    /// Whether an activation is fully described by the function's static layout: a nested,
    /// non-derived function whose parameters all live in registers, with no rest
    /// array, self binding, `arguments` object, parameter-scope `arguments` error, inherited
    /// `with` scope or observable implicit bindings. Such a frame needs only its storage sized
    /// (cleared when no root map lets the collector skip stale registers), its parameters
    /// placed and its scalar state set; see `activate_plain_frame`.
    #[inline]
    pub fn plain_activation(&self, program: &ResidualProgram) -> bool {
        self.call_plan(program).plain
    }

    /// Whether every parameter slot is named by its binding rather than a hidden parameter
    /// name, as a list that binds directly names them (`FunctionCompiler::binds_parameters_directly`):
    /// a rest list of identifiers then fills its last slot with the rest array and binds
    /// nothing else.
    /// `name` spells an atom of the function's table (the program's, or the compiler's while
    /// it lays the function out).
    pub(super) fn parameters_bind_directly<'n>(
        &self,
        name: impl Fn(usize) -> Option<&'n str>,
    ) -> bool {
        self.local_atoms[..usize::from(self.params).min(self.local_atoms.len())]
            .iter()
            .all(|atom| {
                usize::try_from(*atom)
                    .ok()
                    .and_then(&name)
                    .is_some_and(|name| !name.starts_with('\0'))
            })
    }

    /// Whether each parameter lives in its own named slot: a simple list, or a rest list that
    /// binds directly (`parameters_bind_directly`). Selective capture layouts, environment
    /// activations and promoted locals all require it, and the compiler and the validator
    /// read this one rule.
    #[inline]
    pub(crate) fn parameters_own_their_slots<'n>(
        &self,
        name: impl Fn(usize) -> Option<&'n str>,
    ) -> bool {
        self.simple_parameters || self.rest && self.parameters_bind_directly(name)
    }

    /// Whether each argument arrives in a slot of its own that only the activation's own
    /// loads and stores reach: `parameters_own_their_slots`, or a list without a rest
    /// parameter whose patterns or defaults bind its names apart, each argument then in its
    /// hidden parameter slot (`HIDDEN_PARAMETER_PREFIX`). Promoted locals require it.
    pub(crate) fn arguments_own_their_slots<'n>(
        &self,
        name: impl Fn(usize) -> Option<&'n str>,
    ) -> bool {
        self.parameters_own_their_slots(&name)
            || !self.rest
                && self.local_atoms[..usize::from(self.params).min(self.local_atoms.len())]
                    .iter()
                    .all(|atom| {
                        usize::try_from(*atom)
                            .ok()
                            .and_then(&name)
                            .is_some_and(|name| name.starts_with(HIDDEN_PARAMETER_PREFIX))
                    })
    }

    /// The body's back edges, as (source pc, target pc), in source order (`back_edges_of`).
    #[inline]
    pub(crate) fn back_edges(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        back_edges_of(self.instructions())
    }

    /// Whether some jump of the body targets its own or an earlier instruction: a loop.
    #[inline]
    pub fn loops(&self) -> bool {
        self.back_edges().next().is_some()
    }

    /// Whether an activation can suspend: an `await`, or a `yield` of a generator.
    pub fn suspends(&self) -> bool {
        // By opcode alone: a wide record's opcode is in the side table.
        self.code.iter().any(|packed| {
            if packed.is_wide() {
                self.wide[packed.wide_index()].op().suspends()
            } else {
                packed.op().suspends()
            }
        })
    }

    /// Whether a suspension of the function parks its frame in a record a lane resumes from: a
    /// generator or an async function. An arrow's `this` is its environment's, which each
    /// resumption reads again (`Vm::window_this`).
    #[inline]
    pub(super) fn suspends_in_record(&self) -> bool {
        self.is_generator || self.is_async
    }

    /// Whether its locals and the environment its closures capture can live in a window past
    /// its registers: the layout an environment activation (`CallPlan::environment_activation`)
    /// and a suspended generator's window (`CallPlan::suspended_environment`) share. Each
    /// local that is not promoted is a frame local, the captured ones owned by the environment,
    /// and every instruction that addresses one is a record the window's handlers read
    /// (`window_reads_locals`); the promoted ones are registers, which the window's register
    /// file holds as it holds every register. A function's own name binding is a local too,
    /// which the entry initializes with the callee and whose stores leave the lane
    /// (`specialize_environment_window`).
    pub(super) fn locals_ride_window(&self, tables: &impl FactTables) -> bool {
        self.arguments_own_their_slots(|atom| tables.atom_name(atom))
            && (self.arguments_slot.is_none() || self.reads_passed_arguments_only() || self.arguments_ride_window())
            // The implicit bindings `activation_binding_reads` names, but for clones, are a frame's:
            // a suspended function's record keeps them (and gives them to the environment its
            // window makes, `window_environment`), and the opcodes that read them
            // exit the lane to the frame it becomes.
            && (self.names_resolve_in_window() || self.holds_scope())
            && (!self.reads_implicit_bindings(tables) || self.suspends_in_record())
            && self.instructions().all(|instruction| {
                instruction.op().immediate_role() != ImmediateRole::SuperinstructionIndex
                    && self.window_reads_locals(tables, instruction)
            })
    }

    /// Whether the handlers of an environment window read every local `instruction` addresses:
    /// the local loads, stores and dead-zone openings, a field read from a plain local
    /// (`plain_local_operand`), a binary operator of a suspending function over plain
    /// locals, whose operands and numeric target the window holds (`lane_store_numeric_local`),
    /// the reads of the values
    /// passed, which the window keeps, and a function's store to a `var` binding its Annex B
    /// block function declares (`StoreVarBinding`), which is a store to the slot: only a
    /// program's root stores through the global object or an eval's record.
    // HAND-WRITTEN [dispatches per opcode or row]
    // Why: matches local and store ops per row to decide whether a window reads frame locals or arguments.
    // Delete by: a reads query on the staged row (staged/effects.rs) for local slots replaces this match.
    pub(super) fn window_reads_locals(
        &self,
        tables: &impl FactTables,
        instruction: WideInstruction,
    ) -> bool {
        let op = instruction.op();
        instruction.addressed_local_slots().next().is_none()
            || match op {
                Op::LoadLocal
                | Op::LoadLocalPlain
                | Op::LoadEnvLocal
                | Op::StoreLocal
                | Op::StoreLocalPlain
                | Op::StoreEnvLocal
                | Op::InitializeTdz => true,
                Op::StoreVarBinding => self.parent.is_some(),
                Op::GetField => instruction
                    .addressed_local_slots()
                    .eq(instruction.local_field_base()),
                Op::Binary | Op::NumericAdd | Op::NumericMultiply if self.suspends_in_record() => {
                    instruction
                        .addressed_local_slots()
                        .all(|slot| self.plain_local(tables, usize::from(slot)))
                }
                _ => op.reads_arguments(),
            }
    }

    /// Whether every name of the function resolves by slot, which an environment window answers: none
    /// goes through a `with` object, a binding site or a dynamic binding (`has_dynamic_scope_access`).
    #[inline]
    pub(super) fn names_resolve_in_window(&self) -> bool {
        !self.inherited_with_scope
            && self.binding_sites.is_empty()
            && !self.has_dynamic_scope_access()
    }

    /// Whether a function may lay out an environment window though it resolves names through `with`
    /// objects, binding sites or dynamic bindings, which its activation's scope chain and, for a
    /// function that suspends, its record carry: one that makes no iteration copy of its environment
    /// (`CloneEnv`), which would have to share them (`Vm::iteration_environment`).
    #[inline]
    pub(super) fn holds_scope(&self) -> bool {
        self.instructions_of(|op| op == Op::CloneEnv)
            .next()
            .is_none()
    }

    /// Whether the `arguments` object a suspending function made on entry rides its window as
    /// the local it was stored in, which the lane reads in place: a
    /// window local, or, for a binding a closure captures, its slot in the environment the
    /// window makes (`mapped_windows::ParameterHome`). A mapped object (`arguments_alias_parameters`) aliases
    /// parameters that live in the window as well, the captured ones among them, which ride the
    /// window's locals until a closure makes its environment and its slots after
    /// (`ParameterHome`): the window's parameter reads and writes go through the object
    /// whose element writes reach the binding
    /// (`LaneStack::window_parameter`).
    #[inline]
    pub fn arguments_ride_window(&self) -> bool {
        self.arguments_slot.is_some() && self.suspends_in_record()
    }
}
