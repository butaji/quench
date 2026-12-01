use super::*;

impl<'a, 'f> Lowering<'a, 'f> {
    pub(super) fn set_tagged(&mut self, state: &mut State, register: Register, bits: ir::Value) {
        self.define(
            state,
            register,
            bits,
            RegisterFact::definition(Type::ANY, Representation::Tagged),
        );
    }

    /// The tagged Boolean a predicate `holds` selects.
    pub(super) fn boolean(&mut self, holds: ir::Value) -> ir::Value {
        boolean_word(&mut self.builder, holds)
    }

    pub(super) fn set_boolean(
        &mut self,
        state: &mut State,
        register: Register,
        boolean: ir::Value,
    ) {
        self.define(
            state,
            register,
            boolean,
            RegisterFact::definition(
                Type::language(quench_runtime::ValueType::Boolean),
                Representation::Tagged,
            ),
        );
    }

    pub(super) fn set_int(&mut self, state: &mut State, register: Register, int: ir::Value) {
        self.define(
            state,
            register,
            int,
            RegisterFact::definition(Type::INT32, Representation::Int32),
        );
    }

    pub(super) fn set_number(&mut self, state: &mut State, register: Register, number: ir::Value) {
        self.define(
            state,
            register,
            number,
            RegisterFact::definition(Type::NUMBER, Representation::Float64),
        );
    }

    /// Prove an exact int32 view once; a Number already in a float register
    /// needs no canonical encoding or tag test to establish that projection.
    pub(super) fn int(
        &mut self,
        state: &mut State,
        register: Register,
        otherwise: ir::Block,
    ) -> ir::Value {
        frame::register_int_value(
            &mut self.builder,
            &mut self.values.registers,
            state,
            register,
            otherwise,
        )
        .word()
    }

    /// Prove Number only for a new untrusted value; later uses read its unboxed view.
    pub(super) fn number(
        &mut self,
        state: &mut State,
        register: Register,
        otherwise: ir::Block,
    ) -> ir::Value {
        frame::register_number_value(
            &mut self.builder,
            &mut self.values.registers,
            state,
            register,
            otherwise,
        )
        .word()
    }

    pub(super) fn canonicalize(&mut self, state: &mut State, pc: usize) {
        for register in 0..state.values.len() {
            if self.is_live(pc, register as Register) && !state.values[register].tagged.current() {
                self.tagged(state, register as Register);
            }
        }
    }

    /// `leave` naming the lowering line that decided the leave, which a diagnostics run reports
    /// (`JsStepDispatch::exit_line`).
    #[track_caller]
    pub(super) fn exit(&mut self, state: &mut State, pc: u32) {
        if self.inputs.vm.diagnostics && !self.analysis.completion.numeric() {
            let line = self.raw_const(Lane::I64, i64::from(std::panic::Location::caller().line()));
            self.store_word(
                regions::dispatch(),
                line,
                self.values.payload,
                std::mem::offset_of!(JsStepDispatch, exit_line) as i32,
            );
        }
        self.leave_at(state, pc);
    }

    /// The PC a leave at `pc` resumes from. A pure callee miss restarts its call. A nested marker names the
    /// parent's call PC, so recovery keeps any already-performed parent effects.
    fn recovery_pc(&self, pc: usize) -> usize {
        let mut pc = pc;
        while let Some(super::super::lane_unit::Origin::Inlined { frame, .. }) =
            self.inputs.unit.origins.get(pc).copied()
        {
            if self.inputs.unit.frames[frame].recovery
                != super::super::lane_unit::CallRecovery::RestartCall
            {
                break;
            }
            pc = self.inputs.unit.markers[frame];
        }
        pc
    }

    /// Leave at `pc` with the interpreter's state: every written register back in the lane's file, but those it already holds.
    pub(super) fn leave_at(&mut self, state: &mut State, pc: u32) {
        if self.analysis.completion.numeric() {
            self.return_at(0);
            return;
        }
        let pc = self.recovery_pc(pc as usize);
        // A kept receiver the interpreter reads is an object again (`virtual_objects`).
        if !state.virtuals.is_empty() {
            self.materialize_virtuals(state, pc);
        }
        let stored = self.stored_at(state, pc);
        self.materialize_inlined(state, pc);
        // A caller-frame leave of a body differs from another storing the same registers only
        // by its exit word: one block stores them for all, the word its parameter.
        let origin = self.inputs.unit.origins.get(pc).copied().unwrap_or(
            super::super::lane_unit::Origin::Caller(self.inputs.unit.end),
        );
        if let (Completion::Body, super::super::lane_unit::Origin::Caller(record)) =
            (self.analysis.completion, origin)
        {
            let block = self.shared_exit_block(stored);
            let word = self.raw_const(Lane::I64, LaneExit::At(record as usize).word() as i64);
            self.goto(block, &[word]);
            return;
        }
        let block = self.exit_block(pc, stored);
        self.goto(block, &[]);
    }

    /// Lowers into `block` from here, sealed where every edge into it is lowered.
    pub(super) fn switch_to(&mut self, block: ir::Block, sealed: bool) {
        self.builder.switch_to_block(block);
        if sealed {
            self.builder.seal_block(block);
        }
    }

    pub(super) fn continue_at(&mut self, state: &mut State, pc: usize) {
        // No block's entry state keeps a receiver as its fields (`virtual_objects`): the
        // instruction that ends a block allocates any live one first, so one reaching an
        // edge is a lowering this code does not make.
        if state
            .virtuals
            .iter()
            .any(|kept| self.is_live(pc, kept.register))
        {
            self.flow.valid = false;
            declined("a kept receiver reaches an edge", pc);
        }
        state.virtuals.clear();
        if !self.analysis.coverage.lowered(pc) {
            self.exit(state, pc as u32);
            return;
        }
        // A block before this one that no edge entered was not lowered.
        let lowered = pc > self.flow.at || self.flow.entered.contains(pc);
        match self
            .analysis
            .blocks
            .get(pc)
            .copied()
            .flatten()
            .filter(|_| lowered)
        {
            // An edge the forward analysis did not see reaches a sealed block: decline.
            Some(_) if pc <= self.flow.at && self.flow.sealable.contains(pc) => {
                self.flow.valid = false;
                declined("an unseen edge reaches a sealed block", pc);
            }
            Some(block) => {
                self.flow.entered.insert(pc);
                self.flow.finishes |= pc <= self.flow.at;
                if self.flow.at < pc {
                    self.hoist_entry(state, pc);
                }
                self.conform(state, pc);
                if self.flow.at < pc {
                    self.arrive(state, pc);
                }
                self.goto(block, &[]);
            }
            None => self.exit(state, pc as u32),
        }
    }

    /// Record `state` arriving at block leader `pc` by one of its forward edges.
    pub(super) fn arrive(&mut self, state: &State, pc: usize) {
        if self.loops.loop_carry.contains_key(&pc) {
            self.loops
                .carried_typed
                .entry(pc)
                .or_default()
                .push(state.proofs.typed.clone());
        }
        if self.flow.forward.get(pc).copied().flatten().is_some() {
            self.flow
                .arrived
                .entry(pc)
                .or_default()
                .push(state.proofs.clone());
        }
    }

    /// Whether no PC from `pc` to `last` retires a view in `kept`, which then drops the views its writes name.
    fn keep_views_through(
        &self,
        kept: &mut smallvec::SmallVec<[TypedProof; INLINE_ARRAY_VIEWS]>,
        pc: usize,
        last: usize,
    ) -> bool {
        for at in pc..=last.min(self.inputs.unit.instructions.len() - 1) {
            let instruction = self.inputs.unit.instructions[at];
            let typed_write = matches!(
                crate::compiled::performed(instruction),
                Some(quench_runtime::staged::Operation::ElementWrite { .. })
            );
            if self.inputs.unit.markers.contains(&at)
                || !retains_array_views(&self.inputs.program.constants, instruction)
                || (typed_write && !self.typed_only_at(at))
            {
                return false;
            }
            kept.retain(|view| {
                instruction
                    .written_registers()
                    .all(|register| register != view.register)
            });
        }
        true
    }

    /// The typed views every forward edge into the loop block `pc` arrived with (`loop_carry`), kept where no PC of the
    /// loop (`pc` to its last entering PC) retires one: each is a typed-only access, keeps array views, and writes no
    /// register a view names. The views were proved before the loop, in blocks over all its forward edges.
    pub(super) fn carry_typed_views(&mut self, state: &mut State, pc: usize) {
        let Some(&(edges, last)) = self.loops.loop_carry.get(&pc) else {
            return;
        };
        let Some(arrived) = self.loops.carried_typed.remove(&pc) else {
            return;
        };
        let Some((first, rest)) = arrived.split_first().filter(|_| arrived.len() == edges) else {
            return;
        };
        let mut kept: smallvec::SmallVec<[TypedProof; INLINE_ARRAY_VIEWS]> = first
            .iter()
            .copied()
            .filter(|view| rest.iter().all(|other| other.contains(view)))
            .collect();
        if kept.is_empty() {
            return;
        }
        if self.keep_views_through(&mut kept, pc, last) {
            state.proofs.typed = kept;
        }
    }

    /// The local proofs every forward edge into `pc` arrived with, as the same values, for
    /// a block no other edge enters: each was made in a block over all of them, so over this.
    pub(super) fn keep_shared_proofs(&mut self, state: &mut State, pc: usize) {
        let Some(edges) = self.flow.forward.get(pc).copied().flatten() else {
            return;
        };
        let Some(arrived) = self.flow.arrived.remove(&pc) else {
            return;
        };
        let Some((first, rest)) = arrived.split_first().filter(|_| arrived.len() == edges) else {
            return;
        };
        for (index, header) in state.proofs.headers.iter_mut().enumerate() {
            *header = first.headers[index].filter(|proof| {
                rest.iter()
                    .all(|other| other.headers[index] == Some(*proof))
            });
        }
        state.proofs.readable.clear();
        for arrived in &arrived {
            for owner in arrived.readable.iter() {
                state.proofs.readable.insert(owner);
            }
        }
        state.proofs.layouts = first
            .layouts
            .iter()
            .filter(|(key, projection)| {
                rest.iter()
                    .all(|other| other.layouts.get(key) == Some(projection))
            })
            .map(|(key, projection)| (*key, *projection))
            .collect();
        state.proofs.global = first
            .global
            .filter(|kept| rest.iter().all(|other| other.global == Some(*kept)));
        state.proofs.receivers = first
            .receivers
            .iter()
            .filter(|register| rest.iter().all(|other| other.receivers.contains(register)))
            .copied()
            .collect();
        state.proofs.fields = first
            .fields
            .iter()
            .copied()
            .filter(|field| rest.iter().all(|other| other.fields.contains(field)))
            .collect();
        state.proofs.int32_projections = first
            .int32_projections
            .iter()
            .copied()
            .filter(|projection| {
                rest.iter()
                    .all(|other| other.int32_projections.contains(projection))
            })
            .collect();
        state.proofs.numbers = first
            .numbers
            .iter()
            .copied()
            .filter(|projection| rest.iter().all(|other| other.numbers.contains(projection)))
            .collect();
        state.proofs.admitted_captures = first
            .admitted_captures
            .iter()
            .copied()
            .filter(|view| {
                rest.iter()
                    .all(|other| other.admitted_captures.contains(view))
            })
            .collect();
        state.proofs.arrays = first
            .arrays
            .iter()
            .copied()
            .filter(|view| rest.iter().all(|other| other.arrays.contains(view)))
            .collect();
        state.proofs.typed = first
            .typed
            .iter()
            .copied()
            .filter_map(|view| {
                rest.iter().try_fold(view, |joined, other| {
                    other
                        .typed
                        .iter()
                        .find(|proof| {
                            TypedProof {
                                kept: joined.kept,
                                ..**proof
                            } == joined
                        })
                        .map(|proof| TypedProof {
                            kept: joined.kept | proof.kept,
                            ..joined
                        })
                })
            })
            .collect();
        state.proofs.stable = first.stable && rest.iter().all(|other| other.stable);
        state.proofs.realm = first.realm && rest.iter().all(|other| other.realm);
        state.proofs.specialized = first.specialized && rest.iter().all(|other| other.specialized);
        // A block a rotated latch also enters has an edge `rest` does not hold: only a sealable block keeps the homes.
        if self.flow.sealable.contains(pc) {
            state.proofs.homed.clone_from(&first.homed);
            for other in rest {
                state.proofs.meet_homed(&other.homed);
            }
        }
    }

    /// Conform the machine view and discharge the target's semantic requirements.
    pub(super) fn conform(&mut self, state: &mut State, target: usize) {
        let Some(types) = self.analysis.facts.at(target).map(<[Type]>::to_vec) else {
            self.canonicalize(state, target);
            return;
        };
        for (index, ty) in types.iter().copied().enumerate() {
            let register = index as Register;
            if !self.is_live(target, register) {
                continue;
            }
            // A parameter's entry fact varies per call: a mismatched value declines the
            // region (the lane runs the header) instead of exiting native code.
            let saved = self.flow.proving_entry;
            if target == self.analysis.coverage.entry() && index < self.inputs.params {
                self.flow.proving_entry = true;
            }
            let proved = self.conform_register(state, target, register, ty);
            self.flow.proving_entry = saved;
            if !proved {
                return;
            }
        }
    }

    /// One live register conformed to `target`'s fact `ty`; whether the edge still reaches it.
    pub(super) fn conform_register(
        &mut self,
        state: &mut State,
        target: usize,
        register: Register,
        ty: Type,
    ) -> bool {
        let index = usize::from(register);
        let held = state.values[index].value.representation;
        match number_domains::target_representation(ty) {
            Representation::Int32 if held != Representation::Int32 => {
                let exit = self.guard_exit(state, target as u32);
                self.int(state, register, exit);
            }
            Representation::Float64 if held != Representation::Float64 => {
                let exit = self.guard_exit(state, target as u32);
                let number = self.number(state, register, exit);
                let variable = self.float_var(index);
                self.builder.def_var(variable, number);
            }
            Representation::Tagged => {
                self.tagged(state, register);
            }
            Representation::Int32 | Representation::Int64 | Representation::Float64 => {}
        }
        self.conform_object(state, target, register, ty);
        self.conform_language(state, target, register, ty);
        // A fact this edge does not prove and cannot guard leaves at the target, exactly:
        // the edge loses native code, never the body (AGENTS.md, check once).
        if self.proves(state, register, ty, target) {
            return true;
        }
        let exit = self.guard_exit(state, target as u32);
        self.goto(exit, &[]);
        let unreached = self.builder.create_block();
        self.builder.switch_to_block(unreached);
        false
    }

    /// An object fact of the target the edge has not proved: the direct-object family by one
    /// guard, an exact shape guarded on this edge with the owner's header read once, so the
    /// edge keeps native code.
    pub(super) fn conform_object(
        &mut self,
        state: &mut State,
        target: usize,
        register: Register,
        ty: Type,
    ) {
        let index = usize::from(register);
        if ty == Type::DIRECT_OBJECT_FAMILY
            && !state.values[index].value.ty.is_direct_object_family()
        {
            let exit = self.guard_exit(state, target as u32);
            let bits = self.tagged(state, register);
            let object = quench_runtime::staged::value::is_direct_object(
                &mut super::super::object_slots::emit(&mut self.builder),
                bits,
            );
            emit_js_guard(&mut self.builder, object, exit);
            self.refine_object_family(state, bits);
        }
        self.conform_object_shape(state, target, register, ty);
    }

    /// Proves the exact shape of `ty` for the object in `register` on the edge to `target`, where the register's
    /// fact is not already a subtype of it. The owner's header is read once, under the edge's guard.
    fn conform_object_shape(
        &mut self,
        state: &mut State,
        target: usize,
        register: Register,
        ty: Type,
    ) {
        let index = usize::from(register);
        if let Some(shape) = ty.object_shape()
            && !state.values[index].value.ty.is_subtype(ty)
        {
            let exit = self.guard_exit(state, target as u32);
            let header = self.object_header(state, Some(register), false, exit);
            headers::prove_header_shape(
                &mut self.builder,
                state,
                Some(register),
                header,
                shape,
                exit,
            );
            state.values[index] = RegisterFact {
                tagged: state.values[index].tagged,
                ..RegisterFact::definition(Type::direct_object(shape), Representation::Tagged)
            };
        }
    }

    /// A language fact of the target the edge has not proved, when `ty` is exactly a set
    /// `scalar::checkable` names: one guard that the register holds a member, then the set as its
    /// fact. A String member is proved by its direct tag, and any other string by the VM's `typeof`
    /// helper on a slow path only. An array or plain object member (`ARRAY`, `OBJECT_PLAIN`, bits no
    /// `ValueType` names) is proved by its family tag alone. A Number, BigInt or Symbol set is not tested here and leaves to `proves`.
    pub(super) fn conform_language(
        &mut self,
        state: &mut State,
        target: usize,
        register: Register,
        ty: Type,
    ) {
        use quench_runtime::typed_ir::Languages;
        let index = usize::from(register);
        let bits = language_set_bits(ty);
        if !scalar::checkable(bits)
            || Type::languages(bits) != ty
            || state.values[index].value.ty.is_subtype(ty)
        {
            return;
        }
        let value = self.tagged(state, register);
        let exit = self.guard_exit(state, target as u32);
        let others = self.language_member_tests(value, bits);
        if Languages::from_bits(bits).contains(quench_runtime::ValueType::String) {
            self.guard_string_or(value, others, exit);
        } else {
            let member = others.expect("a checkable set names a member");
            emit_js_guard(&mut self.builder, member, exit);
        }
        state.values[index] = RegisterFact {
            tagged: state.values[index].tagged,
            ..RegisterFact::definition(ty, Representation::Tagged)
        };
    }

    /// The one-word tests of the language set `bits`' members other than String, any of which proves the value.
    pub(super) fn language_member_tests(
        &mut self,
        value: ir::Value,
        bits: u16,
    ) -> Option<ir::Value> {
        use quench_runtime::ValueType::String as Text;
        use quench_runtime::staged::Stage;
        use quench_runtime::staged::value::{is_direct_array, is_direct_object};
        use quench_runtime::typed_ir::Languages;
        let stage = &mut super::super::object_slots::emit(&mut self.builder);
        let mut member: Option<ir::Value> = None;
        for kind in CHECKED_KINDS
            .iter()
            .copied()
            .filter(|kind| *kind != Text && Languages::from_bits(bits).contains(*kind))
        {
            // Not in `kinds`: no exact one-word test.
            let Some(test) = language_kind_test(stage, kind, value) else {
                continue;
            };
            member = Some(match member {
                Some(any) => stage.any(any, test),
                None => test,
            });
        }
        // A plain object is the plain family's tag, as `Object` is above; an array is the array tag.
        for family in CHECKED_FAMILIES
            .iter()
            .copied()
            .filter(|family| bits & *family != 0)
        {
            let test = if family == super::super::declared_checks::ARRAY {
                is_direct_array(stage, value)
            } else {
                is_direct_object(stage, value)
            };
            member = Some(match member {
                Some(any) => stage.any(any, test),
                None => test,
            });
        }
        member
    }

    /// Guards that `value` is a direct string, or passes `others`, the tests of the set's other members, leaving
    /// through `exit` where it is neither.
    pub(super) fn guard_string_or(
        &mut self,
        value: ir::Value,
        others: Option<ir::Value>,
        exit: ir::Block,
    ) {
        use quench_runtime::staged::Stage;
        // A direct string is accepted by its tag; any other value falls to the VM's `typeof`
        // test, which only that slow path pays for.
        let direct = quench_runtime::staged::value::is_direct_string(
            &mut super::super::object_slots::emit(&mut self.builder),
            value,
        );
        let accepted = match others {
            Some(others) => super::super::object_slots::emit(&mut self.builder).any(others, direct),
            None => direct,
        };
        let slow = self.builder.create_block();
        let done = self.builder.create_block();
        emit(&mut self.builder).branch_if(accepted, (done, &[]), (slow, &[]));
        self.builder.switch_to_block(slow);
        let name = self.raw_const(
            Lane::I64,
            quench_runtime::bytecode::typeof_name_index("string").expect("a typeof name") as i64,
        );
        let named = self.helper_call(LaneHelper::TypeofIs, &[value, name]);
        let holds = self.raw_compare_imm(Relation::NotEqual, named, 0);
        emit_js_guard(&mut self.builder, holds, exit);
        self.goto(done, &[]);
        self.builder.switch_to_block(done);
    }

    pub(super) fn entry_state(&mut self, pc: usize, registers: usize) -> State {
        let mut state = State::canonical(registers);
        self.home_entry_registers(&mut state, pc);
        let Some(types) = self.analysis.facts.at(pc) else {
            return state;
        };
        for (index, ty) in types.iter().copied().enumerate() {
            if !self.is_live(pc, index as Register) {
                continue;
            }
            let Some(fact) = self.entry_fact(pc, ty) else {
                self.flow.valid = false;
                declined("no entry fact for a live register", pc);
                return state;
            };
            state.values[index] = fact;
        }
        state
    }

    /// The live caller registers a once-entered region entry loaded from their frame slots.
    pub(super) fn home_entry_registers(&self, state: &mut State, pc: usize) {
        if pc == self.analysis.coverage.entry()
            && !self.analysis.completion.numeric()
            && edges::entered_once(&self.inputs.unit.instructions, pc, |at| {
                self.analysis.coverage.lowered(at)
            })
        {
            for register in (0..self.inputs.unit.caller_registers)
                .filter(|register| self.is_live(pc, *register))
            {
                state.proofs.homed.insert(usize::from(register));
            }
        }
    }

    /// The fact a register of type `ty` has at `pc`: guarded at the region entry, a definition after.
    pub(super) fn entry_fact(&self, pc: usize, ty: Type) -> Option<RegisterFact> {
        let entry = pc == self.analysis.coverage.entry();
        RegisterFact::admit(Fact {
            ty,
            representation: number_domains::target_representation(ty),
            binding: if entry {
                BindingTime::Location
            } else {
                BindingTime::Dynamic
            },
            proof: if !entry {
                Proof::Definition
            } else if ty == Type::ANY {
                Proof::CanonicalValue
            } else {
                Proof::EntryGuard
            },
            projection: Projection::Exact,
        })
    }

    /// The unit's block leaders (`leaders`), made once for the unit.
    pub(super) fn unit_leaders(&self) -> &BitSet {
        self.hoists
            .unit_leaders
            .get_or_init(|| std::rc::Rc::new(leaders(&self.inputs.unit.instructions)))
    }

    /// The one-unit string constant `operand` names, for a strict comparison that decides on its unit
    /// (`Lowering::unit_compare`).
    pub(super) fn one_unit_constant(&self, operand: Operand) -> Option<u16> {
        if operand.kind()? != OperandKind::Constant {
            return None;
        }
        match self
            .inputs
            .program
            .constants
            .get(usize::from(operand.payload()))?
        {
            quench_runtime::bytecode::Constant::String(text) => {
                let mut units = text.encode_utf16();
                let unit = units.next()?;
                units.next().is_none().then_some(unit)
            }
            quench_runtime::bytecode::Constant::StringUnits(units) => match units[..] {
                [unit] => Some(unit),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether unit `register` is live at unit `pc`. Without unit masks: the frame that owns
    /// it is in the chain of frames `pc` runs in, and its function's masks keep it live at
    /// the frame's own PC there (the PC itself for the innermost, its call's for each frame
    /// around it).
    pub(super) fn is_live(&self, pc: usize, register: Register) -> bool {
        if self.holds_callee_register(pc, register) {
            return true;
        }
        match &self.analysis.live {
            Liveness::Unit(masks) => masks
                .as_deref()
                .is_none_or(|live| live.is_live(pc, register)),
            Liveness::Frames { caller, frames } => {
                self.frames_live(pc, register, (*caller, frames))
            }
        }
    }

    /// Whether `register` is the callee register of an inlined frame bound by its function that `pc` runs in. Such a frame
    /// names no closure (a closed-world call, `CalleeBinding::Function`): a leave inside it rebuilds the activation
    /// from the closure its callee register holds (`body_inlined_activation_in_lane`), so that register lives through the frame.
    pub(super) fn holds_callee_register(&self, pc: usize, register: Register) -> bool {
        let mut open = match self.inputs.unit.origins.get(pc).copied() {
            Some(super::super::lane_unit::Origin::Inlined { frame, .. }) => Some(frame),
            _ => None,
        };
        while let Some(index) = open {
            let inlined = self.inputs.unit.frames[index];
            if inlined.target.identity().is_none() && inlined.callee_register == register {
                return true;
            }
            open = inlined.parent;
        }
        false
    }

    /// Whether `register` is live at `pc` by the masks of the frames `pc` runs in and the caller's.
    pub(super) fn frames_live(
        &self,
        pc: usize,
        register: Register,
        (caller, frames): (
            Option<&quench_runtime::compile::liveness::RegisterMasks>,
            &[Option<&quench_runtime::compile::liveness::RegisterMasks>],
        ),
    ) -> bool {
        let (mut frame, mut at) = match self.inputs.unit.origins.get(pc).copied() {
            Some(super::super::lane_unit::Origin::Inlined { frame, pc }) => (Some(frame), pc),
            Some(super::super::lane_unit::Origin::Caller(pc)) => (None, pc),
            None => (None, self.inputs.unit.end),
        };
        while let Some(index) = frame {
            let inlined = self.inputs.unit.frames[index];
            if (inlined.base..inlined.base + inlined.registers).contains(&register) {
                return frames[index]
                    .is_none_or(|live| live.is_live(at as usize, register - inlined.base));
            }
            (frame, at) = (inlined.parent, inlined.call);
        }
        register < self.inputs.unit.caller_registers
            && caller.is_none_or(|live| live.is_live(at as usize, register))
    }

    pub(super) fn operand_number(
        &mut self,
        state: &mut State,
        operand: Operand,
        otherwise: ir::Block,
    ) -> Option<ir::Value> {
        frame::operand_number(
            &mut self.builder,
            &mut self.values.registers,
            state,
            &self.inputs.program.constants,
            operand,
            otherwise,
        )
        .map(quench_runtime::staged::Float64::word)
    }

    /// An operand's int32 value, statically where it is a constant int32.
    pub(super) fn operand_int(
        &mut self,
        state: &mut State,
        operand: Operand,
        otherwise: ir::Block,
    ) -> Option<ir::Value> {
        frame::operand_int(
            &mut self.builder,
            &mut self.values.registers,
            state,
            &self.inputs.program.constants,
            operand,
            otherwise,
        )
        .map(quench_runtime::staged::Int32::word)
    }

    /// An operand's tagged bits: its register's, or its immediate constant's.
    pub(super) fn operand_tagged(
        &mut self,
        state: &mut State,
        operand: Operand,
    ) -> Option<ir::Value> {
        match operand.kind()? {
            OperandKind::Register => Some(self.tagged(state, operand.register_index()?)),
            OperandKind::Constant => {
                let (value, _) = self.constant_value(usize::from(operand.payload()))?;
                Some(self.identity_constant(value))
            }
            OperandKind::Field | OperandKind::Local => None,
        }
    }

    pub(super) fn operand_supported(&self, operand: Operand) -> bool {
        match operand.kind() {
            Some(OperandKind::Register) => operand
                .register_index()
                .is_some_and(|r| r < self.inputs.unit.registers),
            Some(OperandKind::Constant) => self
                .inputs
                .program
                .constants
                .get(usize::from(operand.payload()))
                .and_then(super::super::facts::immediate)
                .is_some(),
            _ => false,
        }
    }
}
