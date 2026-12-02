use super::*;

#[path = "entry_proofs/helpers.rs"]
mod helpers;

#[path = "entry_proofs/field_uses.rs"]
mod field_uses;

impl Lowering<'_, '_> {
    /// Whether this run is a lane body, whose callers pass its receiver and captures as the
    /// entry's words; a loop region reads the payload's.
    pub(super) fn body_entry(&self) -> bool {
        matches!(
            self.analysis.coverage,
            Coverage::Prefix | Coverage::PrefixFrom(_)
        )
    }

    /// The facts every run proves once at entry.
    pub(super) fn entry_facts(
        &mut self,
        instructions: &[WideInstruction],
        loops: &[(usize, usize)],
        leaders: &BitSet,
    ) -> Entry {
        let this_bits = self.entry_this_bits();
        let accesses_fields = self.accesses_fields(instructions);
        let receiver = self.entry_receiver(accesses_fields, this_bits);
        let this = self.builder.declare_var(types::I64);
        self.builder.def_var(this, this_bits);
        let receiver_shapes = self.entry_receiver_shapes(&receiver);
        let store_atoms = self.entry_store_atoms(instructions);
        let (capture_values, capture_len, capture_stores) = self.entry_capture_variables();
        let environment = self.builder.declare_var(types::I64);
        let storage = self.environment_word();
        self.builder.def_var(environment, storage);
        let mut miss = None;
        let object_table = accesses_fields.then(|| self.entry_object_table(&mut miss));
        let EntryCalls {
            calls,
            call_receivers,
            ..
        } = self.admit_entry_calls(instructions, &mut miss);
        let fields = self.bind_entry_fields(instructions, loops, leaders, &mut miss, object_table);
        self.admit_store_domains(instructions, &mut miss);
        let records = self.entry_field_records(instructions, &receiver, object_table, &mut miss);
        if let Some(miss) = miss {
            self.decline_entry(miss);
        }
        Entry {
            receiver,
            object_table,
            records,
            receiver_shapes,
            store_atoms,
            capture_values,
            capture_len,
            capture_stores,
            environment,
            this,
            fields,
            calls,
            call_receivers,
        }
    }

    /// The receiver's bits the entry's helpers start with.
    pub(super) fn entry_this_bits(&mut self) -> ir::Value {
        match self.inputs.helpers {
            LaneHelpers::Numeric => unreachable!("Number signatures have no receiver"),
            LaneHelpers::Bound(..) => self.fixed_this(),
            LaneHelpers::Linked(..) => unreachable!("helper table bound before entry facts"),
            _ => self.entry_receiver_bits(),
        }
    }

    /// The entry's receiver of `this_bits`: a direct object where the unit accesses fields, else none.
    pub(super) fn entry_receiver(
        &mut self,
        accesses_fields: bool,
        this_bits: ir::Value,
    ) -> LaneReceiver {
        // Code that holds the lane's `this` trust takes the receiver as a direct object (`StableFacts::this_trust`).
        let trusted = accesses_fields
            && self.inputs.vm.this_trusted
            && self.inputs.vm.online.is_some()
            && self.analysis.completion == Completion::Body;
        self.effects.stable.this_trust |= trusted;
        if accesses_fields {
            emit_lane_receiver(&mut self.builder, self.values.payload, this_bits, trusted)
        } else {
            self.absent_receiver()
        }
    }

    /// The variables of the running activation's dense capture slots (`EnvironmentSlots::native_dense_view`),
    /// fixed for the run; each read loads its slot where it runs, after any call that may
    /// have stored to it.
    pub(super) fn entry_capture_variables(&mut self) -> (Variable, Variable, Variable) {
        let capture_values = self.builder.declare_var(types::I64);
        let capture_len = self.builder.declare_var(types::I64);
        let capture_stores = self.builder.declare_var(types::I64);
        let (values, len, stores) = self.entry_capture_words();
        self.builder.def_var(capture_values, values);
        self.builder.def_var(capture_len, len);
        self.builder.def_var(capture_stores, stores);
        (capture_values, capture_len, capture_stores)
    }

    /// The failure block of the entry's guards, made at the first guard that needs it.
    pub(super) fn miss_block(&mut self, miss: &mut Option<ir::Block>) -> ir::Block {
        *miss.get_or_insert_with(|| self.builder.create_block())
    }

    /// This heap's object record table, proved non-null at entry.
    pub(super) fn entry_object_table(
        &mut self,
        miss: &mut Option<ir::Block>,
    ) -> CheckedObjectTable {
        let base = emit_js_record_base(
            &mut self.builder,
            self.values.payload,
            std::mem::offset_of!(JsStepDispatch, head.object_record_base),
        );
        let exit = self.miss_block(miss);
        CheckedObjectTable::prove(&mut self.builder, base, exit)
    }

    /// Declines the whole run at its start through the entry's failure block `miss`, and continues in a block that
    /// the admitted entry reaches.
    pub(super) fn decline_entry(&mut self, miss: ir::Block) {
        let admitted = self.builder.create_block();
        self.goto(admitted, &[]);
        self.builder.switch_to_block(miss);
        self.builder.set_cold_block(miss);
        // No guest operation has run and canonical registers are untouched.
        // Decline the whole run once, at its start, even for a speculative unused binding.
        let origin = |pc: usize| match self.inputs.unit.origins[pc] {
            super::super::lane_unit::Origin::Caller(pc) => u64::from(pc),
            super::super::lane_unit::Origin::Inlined { .. } => {
                unreachable!("a run starts in the caller")
            }
        };
        self.return_at(origin(self.analysis.coverage.entry()));
        self.builder.switch_to_block(admitted);
    }

    /// Admits the invariant receivers and callees of the unit's inlined calls at entry.
    // HAND-WRITTEN [Operation Move; dispatches per opcode or row]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn admit_entry_calls(
        &mut self,
        instructions: &[WideInstruction],
        miss: &mut Option<ir::Block>,
    ) -> EntryCalls {
        let frames = self.inputs.unit.frames.len();
        let mut found = EntryCalls {
            admitted: smallvec::SmallVec::new(),
            receivers: smallvec::SmallVec::new(),
            calls: BitSet::with_capacity(frames),
            call_receivers: BitSet::with_capacity(frames),
        };
        if self.analysis.completion.numeric() {
            return found;
        }
        // Roots name canonical caller homes never written by this unit.
        // Local Move aliases are valid only within their basic block.
        let roots: Vec<_> = (0..self.inputs.unit.registers)
            .map(|register| {
                (register < self.inputs.unit.caller_registers
                    && !self.flow.written.contains(usize::from(register)))
                .then_some(register)
            })
            .collect();
        let mut aliases = roots.clone();
        for (pc, instruction) in instructions.iter().copied().enumerate() {
            if self.analysis.blocks[pc].is_some() {
                aliases.copy_from_slice(&roots);
            }
            if !self.admits_at_entry(pc) {
                continue;
            }
            if let Some(frame) = self
                .inputs
                .unit
                .markers
                .iter()
                .position(|marker| *marker == pc)
            {
                self.admit_marked_call(frame, &aliases, &mut found, miss);
            }
            let root = (matches!(
                super::super::decoded(instruction),
                Some(quench_runtime::staged::Operation::Move { .. })
            ))
            .then(|| aliases[usize::from(instruction.register_b())])
            .flatten();
            for register in writes(instruction) {
                aliases[usize::from(register)] = root;
            }
        }
        for (root, recovery) in std::mem::take(&mut found.receivers) {
            let receiver = self.raw_load(
                Lane::I64,
                regions::frame(),
                self.values.registers_base,
                register_offset(root),
            );
            let matched = self.receiver_recovery(receiver, recovery);
            let exit = self.miss_block(miss);
            emit_js_guard(&mut self.builder, matched, exit);
        }
        found
    }

    /// The admissions of the inlined call of `frame`, which the entry's marker names: its invariant receiver, and the
    /// function its callee register holds, each through the register `aliases` name.
    pub(super) fn admit_marked_call(
        &mut self,
        frame: usize,
        aliases: &[Option<Register>],
        found: &mut EntryCalls,
        miss: &mut Option<ir::Block>,
    ) {
        let call = self.inputs.unit.frames[frame];
        let program = self.inputs.program;
        let body = program.function(call.target.function as usize);
        let numeric = restartable_numeric_function(program, body, body.instructions());
        if !(call.recovery == super::super::lane_unit::CallRecovery::RestartCall && numeric)
            && let Some(root) = aliases[usize::from(call.receiver)]
        {
            let recovery = ReceiverRecovery::for_body(body);
            if let Some((_, required)) =
                found.receivers.iter_mut().find(|(owner, _)| *owner == root)
            {
                if recovery == ReceiverRecovery::Object {
                    *required = recovery;
                }
            } else {
                found.receivers.push((root, recovery));
            }
            found.call_receivers.insert(frame);
        }
        if call.alternative.is_none()
            && numeric
            && !self.closed_proves(frame)
            && let Some(root) = aliases[usize::from(call.callee_register)]
        {
            self.admit_callee_binding(root, call.target, found, miss);
            found.calls.insert(frame);
        }
    }

    /// Guards that the caller register `root` holds `target`'s callee, once per binding.
    pub(super) fn admit_callee_binding(
        &mut self,
        root: Register,
        target: super::super::lane_unit::CallTarget,
        found: &mut EntryCalls,
        miss: &mut Option<ir::Block>,
    ) {
        let binding = (root, target);
        if found.admitted.contains(&binding) {
            return;
        }
        let callee = self.raw_load(
            Lane::I64,
            regions::frame(),
            self.values.registers_base,
            register_offset(root),
        );
        let matched = match target.callee {
            CalleeBinding::Function => self.function_binding(callee, target.function),
            CalleeBinding::Identity(identity)
            | CalleeBinding::Forwarded {
                callee: identity, ..
            } => self.is_identity(callee, identity),
        };
        let exit = self.miss_block(miss);
        emit_js_guard(&mut self.builder, matched, exit);
        found.admitted.push(binding);
    }

    /// Binds each field site the unit's instructions use to its slot at entry, where the helpers are bound.
    pub(super) fn bind_entry_fields(
        &mut self,
        instructions: &[WideInstruction],
        loops: &[(usize, usize)],
        leaders: &BitSet,
        miss: &mut Option<ir::Block>,
        object_table: Option<CheckedObjectTable>,
    ) -> smallvec::SmallVec<[(u16, FieldSlotBinding); INLINE_FIELD_BINDINGS]> {
        let mut fields = smallvec::SmallVec::new();
        if !matches!(self.inputs.helpers, LaneHelpers::Bound(..)) {
            return fields;
        }
        for (site, repeated, writes) in self.entry_field_uses(instructions, loops, leaders) {
            let exit = self.miss_block(miss);
            let mut binding = emit_js_field_binding(
                &mut self.builder,
                self.values.payload,
                site,
                exit,
                object_table,
            );
            let slot = binding.slot.read(&mut self.builder);
            binding.slot = FieldSlot::Bound(slot);
            // A slot whose writes the run does not admit leaves only at its stores
            // (`EmitFrame::bound_store`): the rest of the run, which reads it by shape, holds.
            if writes != Type::NEVER {
                binding.admitted = Some(self.field_writes_admitted(&mut binding, writes));
            }
            // The extra entry arithmetic pays for repeated receiver loads.
            // A one-off access keeps its cheaper storage-plus-slot form.
            if repeated {
                binding.arena = binding.arena.bind(&mut self.builder, slot);
            }
            fields.push((site, binding));
        }
        fields
    }

    /// Pushes the cache sites of the field read `instruction` makes: its lookup's site, and a field chain's further sites.
    fn push_get_field_sites(
        &self,
        instruction: &WideInstruction,
        sites: &mut smallvec::SmallVec<[u16; 3]>,
    ) {
        match instruction.field_lookup() {
            Some(FieldLookup::Atom { cache_site, .. }) => sites.push(cache_site),
            Some(FieldLookup::Site(site)) => {
                let site = self.inputs.program.field_sites[site];
                sites.push(site.first.1);
                if let Some((_, cache)) = site.second {
                    sites.push(cache);
                }
                if instruction.writes_current_this()
                    && let Some((_, cache)) = site.sink
                {
                    sites.push(cache);
                }
            }
            _ => {}
        }
    }

    /// The field cache sites `instruction` accesses. A field chain names sequential sites, not alternatives for
    /// one polymorphic access. Bind each distinct column once.
    pub(super) fn field_use_sites(
        &self,
        instruction: &WideInstruction,
    ) -> smallvec::SmallVec<[u16; 3]> {
        let mut sites = smallvec::SmallVec::<[u16; 3]>::new();
        match () {
            _ if matches!(
                crate::compiled::performed(instruction),
                // HAND-WRITTEN [Operation GetField]
                // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
                // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
                Some(quench_runtime::staged::Operation::GetField { .. })
            ) =>
            {
                self.push_get_field_sites(instruction, &mut sites);
            }
            _ if matches!(
                crate::compiled::decoded(instruction),
                // HAND-WRITTEN [Operation SetField]
                // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
                // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
                Some(quench_runtime::staged::Operation::SetField { .. })
            ) =>
            {
                sites.push(instruction.cache_site_index())
            }
            _ => {}
        }
        sites
    }

    /// The type the run stores through the field cache `site` of `instruction` at `pc`: the stored register's type, or
    /// `ANY` through an inlined `this` write's sink, else none.
    // HAND-WRITTEN [Operation SetField]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn site_write_domain(
        &self,
        pc: usize,
        instruction: &WideInstruction,
        site: u16,
        instructions: &[WideInstruction],
        leaders: &BitSet,
    ) -> Type {
        if matches!(
            crate::compiled::decoded(instruction),
            Some(quench_runtime::staged::Operation::SetField { .. })
        ) {
            self.analysis
                .facts
                .before(
                    pc,
                    instruction.register_a(),
                    instructions,
                    leaders,
                    &self.inputs.program.constants,
                    &writes,
                    self.analysis.native_calls,
                )
                .machine()
        } else if instruction.writes_current_this()
            && matches!(instruction.field_lookup(), Some(FieldLookup::Site(index))
                if self.inputs.program.field_sites[index].sink.is_some_and(|(_, sink)| sink == site))
        {
            Type::ANY
        } else {
            Type::NEVER
        }
    }

    /// Per receiver shape a field site folds, whether the receiver has it.
    pub(super) fn entry_receiver_shapes(
        &mut self,
        receiver: &LaneReceiver,
    ) -> BTreeMap<u32, Variable> {
        let mut receiver_shapes = BTreeMap::new();
        for field in self
            .inputs
            .fields
            .iter()
            .flatten()
            .flatten()
            .filter(|field| !field.guessed())
        {
            if receiver_shapes.contains_key(&field.shape) {
                continue;
            }
            let shape = self.builder.use_var(receiver.shape);
            let same = self.raw_compare_imm(Relation::Equal, shape, i64::from(field.shape));
            let variable = self.builder.declare_var(types::I8);
            self.builder.def_var(variable, same);
            receiver_shapes.insert(field.shape, variable);
        }
        receiver_shapes
    }

    /// Per atom the unit stores, whether the run admits direct stores of it. A direct store of an
    /// atom needs a specialized run and no method cache naming it; a run that makes no call
    /// changes neither (`emit_js_own_field_set`, `Lowering::site_store`).
    pub(super) fn entry_store_atoms(
        &mut self,
        instructions: &[WideInstruction],
    ) -> BTreeMap<Atom, Variable> {
        let mut store_atoms = BTreeMap::new();
        let stored = self.stored_field_atoms(instructions);
        for atom in stored {
            if let std::collections::btree_map::Entry::Vacant(slot) = store_atoms.entry(atom) {
                let admitted = self.emit_store_atom_admitted(atom);
                let variable = self.builder.declare_var(types::I8);
                self.builder.def_var(variable, admitted);
                slot.insert(variable);
            }
        }
        store_atoms
    }

    /// The atoms of the field stores a unit makes: its `SetField`s, and the sinks of its
    /// `GetField`s on the current receiver, in instruction order.
    // HAND-WRITTEN [Operation GetField; Operation SetField; dispatches per opcode or row]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    fn stored_field_atoms(&self, instructions: &[WideInstruction]) -> Vec<Atom> {
        instructions
            .iter()
            .filter_map(|instruction| match () {
                _ if matches!(
                    crate::compiled::decoded(instruction),
                    Some(quench_runtime::staged::Operation::SetField { .. })
                ) =>
                {
                    Some(instruction.atom_index())
                }
                _ if matches!(
                    crate::compiled::performed(instruction),
                    Some(quench_runtime::staged::Operation::GetField { .. })
                ) && instruction.writes_current_this() =>
                {
                    match instruction.field_lookup() {
                        Some(FieldLookup::Site(index)) => self
                            .inputs
                            .program
                            .field_sites
                            .get(index)
                            .and_then(|site| site.sink)
                            .map(|(atom, _)| atom),
                        _ => None,
                    }
                }
                _ => None,
            })
            .collect()
    }

    /// Whether the entry edge admits the inlined call at `pc`, a call a run may skip
    /// (`packet != null`) and so not one every run may be refused for: a body that left at
    /// its entry once admits them at their markers instead (`Lowering::inline_call`).
    pub(super) fn admits_at_entry(&self, pc: usize) -> bool {
        self.analysis.facts.reached(pc)
            && !self.inputs.generic.contains(&entry_leave(self.inputs.unit))
    }

    /// `invariant_field_records`; a body that left at its entry binds only its own receiver's
    /// record there (an object on every run of a method): the reads of a register it hoisted ran
    /// under a branch (`packet != null`) and the run declined at its start.
    pub(super) fn entry_field_records(
        &mut self,
        instructions: &[WideInstruction],
        receiver: &LaneReceiver,
        object_table: Option<CheckedObjectTable>,
        miss: &mut Option<ir::Block>,
    ) -> Vec<Option<ObjectRecord>> {
        let receiver_only = self.inputs.generic.contains(&entry_leave(self.inputs.unit));
        self.invariant_field_records(instructions, receiver, object_table, miss, receiver_only)
    }

    /// The register (or `unit.registers` for `this`) whose object the field access at `pc` reads or
    /// writes, where `instruction` is one.
    // HAND-WRITTEN [Operation GetField; Operation SetField; dispatches per opcode or row]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn field_owner(&self, pc: usize, instruction: WideInstruction) -> Option<usize> {
        let count = usize::from(self.inputs.unit.registers);
        match () {
            // A native method's read folds to its holder's function whatever its receiver (`fold_native_member`):
            // a string primitive's `charCodeAt` reads no object's field.
            _ if matches!(
                self.inputs.global_reads.get(&pc),
                Some(quench_runtime::vm::global_facts::GlobalRead::NativeMember { .. })
            ) =>
            {
                None
            }
            _ if matches!(
                crate::compiled::performed(instruction),
                Some(quench_runtime::staged::Operation::GetField { .. })
            ) && !super::super::reads_length(self.inputs.program, instruction) =>
            {
                let base = self.field_base(pc, instruction);
                base.and_then(|base| {
                    if base == quench_runtime::bytecode::FieldBase::THIS {
                        Some(count)
                    } else {
                        base.register_index().map(usize::from)
                    }
                })
                .filter(|_| self.reads_own_field(instruction))
            }
            _ if matches!(
                crate::compiled::decoded(instruction),
                Some(quench_runtime::staged::Operation::SetField { .. })
            ) =>
            {
                Some(
                    match (
                        instruction.field_store_register(),
                        self.inputs.unit.origins[pc],
                    ) {
                        (Some(register), _) => usize::from(register),
                        (None, super::super::lane_unit::Origin::Inlined { frame, .. }) => {
                            usize::from(self.inputs.unit.frames[frame].receiver)
                        }
                        (None, _) => count,
                    },
                )
            }
            _ => None,
        }
    }

    /// Bind physical receiver facts once. The expanded unit's write set owns
    /// invariance, including renamed callee registers and synthesized returns.
    pub(super) fn invariant_field_records(
        &mut self,
        instructions: &[WideInstruction],
        receiver: &LaneReceiver,
        object_table: Option<CheckedObjectTable>,
        miss: &mut Option<ir::Block>,
        receiver_only: bool,
    ) -> Vec<Option<ObjectRecord>> {
        let count = usize::from(self.inputs.unit.registers);
        let owners = self.invariant_field_owners(instructions, receiver_only);
        let mut admitted = vec![None; count + 1];
        let mut records = None;
        for owner in owners.iter() {
            let exit = *miss.get_or_insert_with(|| self.builder.create_block());
            admitted[owner] = Some(if owner == count {
                self.receiver_record(receiver, exit)
            } else {
                let records = match object_table {
                    Some(table) => ObjectTable::Checked(table),
                    None => ObjectTable::Unchecked(*records.get_or_insert_with(|| {
                        emit_js_record_base(
                            &mut self.builder,
                            self.values.payload,
                            std::mem::offset_of!(JsStepDispatch, head.object_record_base),
                        )
                    })),
                };
                let bits = self.register_entry_bits(owner);
                ObjectRecord::prove(&mut self.builder, bits, records, None, exit)
            });
        }
        admitted
    }

    /// The owners of the field accesses of the reachable instructions that hold one record the whole run: the receiver
    /// (the register count) and, unless `receiver_only`, the caller registers the unit never writes.
    pub(super) fn invariant_field_owners(
        &self,
        instructions: &[WideInstruction],
        receiver_only: bool,
    ) -> BitSet {
        let count = usize::from(self.inputs.unit.registers);
        let mut owners: BitSet = BitSet::with_capacity(count + 1);
        let mut reachable = false;
        for (pc, instruction) in instructions.iter().enumerate() {
            if self.analysis.blocks[pc].is_some() {
                reachable = self.analysis.facts.at(pc).is_some();
            }
            if !reachable {
                continue;
            }
            let owner = self.field_owner(pc, *instruction);
            if let Some(owner) = owner.filter(|owner| {
                *owner == count
                    || (!receiver_only
                        && *owner < usize::from(self.inputs.unit.caller_registers)
                        && !self.flow.written.contains(*owner))
            }) {
                owners.insert(owner);
            }
            if instruction.returns_from_frame()
                || instruction.op().control_flow_layout() == ControlFlowLayout::Terminal
            {
                reachable = false;
            }
        }
        owners
    }

    /// Admit once at the edge; later raw stores consume the compile-time domain proof.
    pub(super) fn admit_field_writes(
        &mut self,
        binding: &mut FieldSlotBinding,
        writes: Type,
        exit: ir::Block,
    ) {
        if binding
            .writes
            .is_some_and(|domain| writes.is_subtype(domain))
        {
            if let Some(admitted) = binding.admitted {
                emit_js_guard(&mut self.builder, admitted, exit);
            }
            return;
        }
        let admitted = self.field_writes_admitted(binding, writes);
        emit_js_guard(&mut self.builder, admitted, exit);
    }

    /// Whether the slot `binding` names admits `writes` (`LaneHelper::FieldWriteAdmission`),
    /// the domain then recorded on the binding.
    pub(super) fn field_writes_admitted(
        &mut self,
        binding: &mut FieldSlotBinding,
        writes: Type,
    ) -> ir::Value {
        let shape = self.raw_unary(Unary::ZeroExtend(Lane::I64), binding.receiver);
        let slot = binding.slot.read(&mut self.builder);
        let (admitted, domain) = self.slot_writes_admitted(shape, slot, writes);
        binding.writes = Some(binding.writes.map_or(domain, |held| held.join(domain)));
        admitted
    }

    /// Admits at entry the writes `writes` to `slot` of `shape`, failing through `exit`; a slot whose
    /// words are raw doubles where `raw_double`, which the unit's in-place arms store as such
    /// (`Heap::admit_slot_writes_as`).
    pub(crate) fn admit_slot_writes_as(
        &mut self,
        (shape, slot): (ir::Value, ir::Value),
        writes: Type,
        raw_double: bool,
        exit: ir::Block,
    ) {
        let (admitted, _) = self.slot_writes_admitted_as(shape, slot, writes, raw_double);
        emit_js_guard(&mut self.builder, admitted, exit);
    }

    pub(super) fn slot_writes_admitted(
        &mut self,
        shape: ir::Value,
        slot: ir::Value,
        writes: Type,
    ) -> (ir::Value, Type) {
        self.slot_writes_admitted_as(shape, slot, writes, false)
    }

    pub(super) fn slot_writes_admitted_as(
        &mut self,
        shape: ir::Value,
        slot: ir::Value,
        writes: Type,
        raw_double: bool,
    ) -> (ir::Value, Type) {
        let domain = quench_runtime::typed_ir::SlotType::from_type(writes);
        let encoded = self.raw_const(
            Lane::I64,
            domain as i64
                | if raw_double {
                    RAW_DOUBLE_WRITES as i64
                } else {
                    0
                },
        );
        let helper = self
            .inputs
            .helpers
            .target(&mut self.builder, LaneHelper::FieldWriteAdmission);
        let admitted = emit_lane_helper_call(
            &mut self.builder,
            self.values.payload,
            helper,
            &[shape, slot, encoded],
        );
        (
            self.raw_compare_imm(Relation::NotEqual, admitted, 0),
            domain.ty(),
        )
    }

    pub(super) fn emit_store_atom_admitted(&mut self, atom: Atom) -> ir::Value {
        self.emit_store_atom_admission(atom).0
    }

    /// `emit_store_atom_admitted`, with its two parts where it tests both at the store
    /// (`store_atom_admission`).
    pub(super) fn emit_store_atom_admission(
        &mut self,
        atom: Atom,
    ) -> (ir::Value, Option<(ir::Value, ir::Value)>) {
        if let Some(held) = self.loop_held_atom(atom) {
            return (held, None);
        }
        let specialized = emit_js_payload_word(
            &mut self.builder,
            self.values.payload,
            std::mem::offset_of!(JsStepDispatch, head.stores_specialized),
        );
        let specialized = self.raw_compare_imm(Relation::NotEqual, specialized, 0);
        if let Some(held) = self.store_held_unnamed(atom, specialized) {
            return (held, None);
        }
        let free = self.atom_unnamed(atom);
        (
            self.raw_binary(Binary::And, specialized, free),
            Some((specialized, free)),
        )
    }

    /// Conform the entry's state to the facts at `pc`. A lane body's failed input proof
    /// leaves through one shared block with `LaneExit::Entry`, its specialization's feedback
    /// that the inputs need no contract; other regions leave at `pc`.
    pub(super) fn entry_conform(&mut self, state: &mut State, pc: usize, coverage: Coverage) {
        self.flow.proving_entry =
            matches!(coverage, Coverage::Prefix) && self.analysis.completion.status_and_pc();
        self.conform(state, pc);
        self.flow.proving_entry = false;
        self.guard_entering_ranges(state, pc);
    }

    /// The guards' leaves to fill, once the entry's shared leave (`entry_conform`) is filled:
    /// it leaves with the plan's entry leave, with no register written yet to write back.
    pub(super) fn take_leaves(&mut self) -> Vec<GuardExit> {
        if let Some(block) = self.flow.entry_exit.take() {
            self.switch_to(block, true);
            self.return_entry();
        }
        std::mem::take(&mut self.effects.pending)
    }

    /// The leave of a failed entry proof, before any instruction ran: a lane plan names it
    /// (`LaneExit::Entry`), so the activation's specialization drops the contract that
    /// failed; a Number entry misses, restarting the original call.
    pub(super) fn return_entry(&mut self) {
        match self.analysis.completion {
            Completion::Body => self.return_at(super::super::LaneExit::Entry.word()),
            Completion::Number | Completion::Scalar(_) => self.return_at(0),
        }
    }
}
