use super::*;

impl Lowering<'_, '_> {
    /// A store through a hoisted dense array view at a site that left (`left_here`): a Number in place,
    /// else appended inline (`dense_append`), else the VM's store. A reference first passes the barrier
    /// gate (`frame_elements::store_gate`); a gate miss (a marked or non-direct base) takes the VM's
    /// store directly, and the in-place and appended paths only run past the gate. The VM's store,
    /// which may move any backing, is followed by the reload of every view around `pc`.
    pub(super) fn dense_element_write(
        &mut self,
        state: &mut State,
        array: LoopArray,
        pc: u32,
        instruction: WideInstruction,
        number: bool,
        exit: ir::Block,
    ) {
        let index = self.int(state, instruction.register_c(), exit);
        let (values, length) = self.hoisted_view(array);
        let in_bounds = self.analysis.ranges.in_bounds(pc as usize);
        let value = self.tagged(state, instruction.register_a());
        let base = self.tagged(state, instruction.register_b());
        let key = self.tagged(state, instruction.register_c());
        let (slow, helper, done) = (
            self.builder.create_block(),
            self.builder.create_block(),
            self.builder.create_block(),
        );
        self.builder.set_cold_block(slow);
        self.builder.set_cold_block(helper);
        if !number {
            let mut stage = super::super::object_slots::emit(&mut self.builder);
            frame_elements::store_gate(&mut stage, self.values.payload, base, value, helper)
                .expect("the emit stage continues past its guards");
        }
        let view = super::super::DenseArrayView {
            values,
            length,
            writable: true,
            uncounted: true,
            double: None,
        };
        // The view's backing counts no values (`hoist_arrays`, reload): the store writes the element,
        // and the unknown count stays unknown under the store of a reference as under a Number.
        self.index_write(state, index, value, view, slow, in_bounds);
        self.goto(done, &[]);
        self.dense_write_slow_paths(
            state,
            array,
            pc,
            (index, value, base, key),
            (slow, helper, done),
            exit,
        );
    }

    /// The paths of a dense element write past the in-place store: the append of a store at the end, and the VM's store
    /// that follows it, which an int32 loop leaves instead (`int32_loop`). Both continue at `done`.
    pub(super) fn dense_write_slow_paths(
        &mut self,
        state: &mut State,
        array: LoopArray,
        pc: u32,
        (index, value, base, key): (ir::Value, ir::Value, ir::Value, ir::Value),
        (slow, helper, done): (ir::Block, ir::Block, ir::Block),
        exit: ir::Block,
    ) {
        self.builder.switch_to_block(slow);
        self.builder.seal_block(slow);
        self.dense_append(array, pc, index, value, base, done);
        self.goto(helper, &[]);
        self.builder.switch_to_block(helper);
        self.builder.seal_block(helper);
        if self.int32_loop(array) {
            // An int32 loop's store past the end would make a hole, which its reads do not test for
            // (`int32_loop`): it leaves before any write, and the VM makes the store.
            self.goto(exit, &[]);
        } else {
            let proof = super::super::EmitProof::IndexSetHelper { miss: exit };
            self.step(
                state,
                frame::Edges::ValueGuarded { miss: exit },
                quench_runtime::staged::Operation::IndexSetHelper {
                    base,
                    key,
                    value,
                    proof,
                },
            );
            self.reload_dense_arrays(pc as usize);
            self.goto(done, &[]);
        }
        self.builder.switch_to_block(done);
        self.builder.seal_block(done);
    }

    /// The reads of `instruction`'s lookup, one per site, and the sink a nested read of the
    /// current `this` also stores to.
    pub(super) fn field_chain(
        &self,
        instruction: WideInstruction,
    ) -> Option<(Vec<(Atom, u16)>, Option<(Atom, u16)>)> {
        Some(match instruction.field_lookup()? {
            FieldLookup::Atom {
                atom, cache_site, ..
            } => (vec![(atom, cache_site)], None),
            FieldLookup::Site(index) => {
                let site = *self.inputs.program.field_sites.get(index)?;
                let reads = [Some(site.first), site.second]
                    .into_iter()
                    .flatten()
                    .collect();
                (
                    reads,
                    instruction
                        .writes_current_this()
                        .then_some(site.sink)
                        .flatten(),
                )
            }
        })
    }

    /// The owner and name of a plain read of `instruction`'s lookup (no sink, no completion):
    /// `None` where the lookup names a site the program does not have.
    pub(super) fn plain_field(
        &self,
        instruction: WideInstruction,
        owner: Option<Register>,
        plain: bool,
    ) -> Option<Option<(Option<Register>, Atom)>> {
        Some(match instruction.field_lookup() {
            Some(FieldLookup::Atom { atom, .. }) if plain => Some((owner, atom)),
            Some(FieldLookup::Site(index)) if plain => {
                Some((owner, self.inputs.program.field_sites.get(index)?.first.0))
            }
            _ => None,
        })
    }

    /// A named read: what the instruction does around its value (completing the activation,
    /// storing a sink, a direct array's `length`, a whole-program prototype value, the proofs
    /// the value carries), with the value itself one `GetField` row (`field_value`).
    pub(super) fn get_field(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<bool> {
        let (read, parts) = self.named_read(pc, instruction)?;
        // An OSR region's static field read answers from the entry record, as the verified
        // lowering's does: the value the field held at entry, which the loop does not write.
        if let Some(word) = self.entry_record_word(pc, instruction, &read) {
            return self.entry_field_read(state, pc, instruction, &read, word);
        }
        let exit = self.guard_exit(state, pc as u32);
        let (first, rest) = parts.split_first()?;
        if self.direct_array_length(state, pc, &read, (first, rest), exit) {
            return Some(true);
        }
        let field = self.plain_field(instruction, read.register, read.is_plain())?;
        if self.folds_frozen_value(state, instruction, &read, (first, rest), exit) {
            return Some(true);
        }
        self.chain_field_read(state, pc, instruction, &read, (&parts, field), exit)
    }

    /// The read the instruction at `pc` makes and the sites of its chain: a nested lookup is a chain of reads from one
    /// base, each through its own site; a guard that fails anywhere in it leaves at the instruction, whose reads have no
    /// effect. A nested lookup that writes the current `this` stores the chain's value to `this`'s sink field too, after
    /// its reads (`FieldSite::sink`). `None` where the read does not lower.
    pub(super) fn named_read(
        &self,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<(NamedRead, Vec<(Atom, u16)>)> {
        let completes = self.read_completion(pc, instruction)?;
        let base = self.field_base(pc, instruction)?;
        let (parts, sink) = self.field_chain(instruction)?;
        if !self.named_read_valid(instruction, base, sink.is_some()) {
            return None;
        }
        let read = NamedRead {
            base,
            lookup: instruction.field_lookup()?,
            register: base.register_index(),
            destination: instruction.result_register(),
            sink,
            sink_owner: self.inlined_receiver(pc),
            completes,
        };
        Some((read, parts))
    }

    /// The entry-record word that answers the read at `pc`, where it is a plain read the loop does not write.
    pub(super) fn entry_record_word(
        &self,
        pc: usize,
        instruction: WideInstruction,
        read: &NamedRead,
    ) -> Option<u32> {
        if !read.is_plain() || instruction.writes_current_this() {
            return None;
        }
        self.inputs.entry_fields.get(pc).copied().flatten()
    }

    /// A whole-program prototype value: read the field once here as data, require the
    /// value the closed program gives it, then fold it. A changed prototype fails the
    /// guard and leaves to the shared body. Whether it folded the read.
    pub(super) fn folds_frozen_value(
        &mut self,
        state: &mut State,
        instruction: WideInstruction,
        read: &NamedRead,
        (first, rest): (&(Atom, u16), &[(Atom, u16)]),
        exit: ir::Block,
    ) -> bool {
        rest.is_empty()
            && read.is_plain()
            && !instruction.writes_current_this()
            && self.fold_frozen_field(
                state,
                (read.base, read.lookup),
                *first,
                read.destination,
                exit,
            )
    }

    /// The record a returning read completes the activation at: `Some(None)` for a read that does not return. A returning
    /// read completes the activation with its value, at a caller record; an inlined callee's is the unit's read, move
    /// and jump (`lane_unit`). `None` where the read does not lower.
    pub(super) fn read_completion(
        &self,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<Option<u32>> {
        match (
            instruction.returns_from_frame(),
            self.inputs.unit.origins.get(pc).copied(),
        ) {
            (false, _) => Some(None),
            (true, Some(super::super::lane_unit::Origin::Caller(record)))
                if self.analysis.completion.status_and_pc() =>
            {
                Some(Some(record))
            }
            (true, _) => None,
        }
    }

    /// The receiver register of the inlined frame the instruction at `pc` runs in. An inlined frame's nested site names
    /// its base, and its sink's `this`, by the callee's registers: they are the frame's (`lane_unit::InlinedCall`).
    pub(super) fn inlined_receiver(&self, pc: usize) -> Option<Register> {
        match self.inputs.unit.origins.get(pc) {
            Some(super::super::lane_unit::Origin::Inlined { frame, .. }) => {
                Some(self.inputs.unit.frames[*frame].receiver)
            }
            _ => None,
        }
    }

    /// Whether a named read from `base` lowers: a `this`-writing read has its sink, and a base is a register in the unit or `this`.
    pub(super) fn named_read_valid(
        &self,
        instruction: WideInstruction,
        base: quench_runtime::bytecode::FieldBase,
        has_sink: bool,
    ) -> bool {
        if instruction.writes_current_this() && !has_sink {
            return false;
        }
        let register = base.register_index();
        !(register.is_some_and(|register| register >= self.inputs.unit.registers)
            || (base != quench_runtime::bytecode::FieldBase::THIS && register.is_none()))
    }

    /// An OSR region's static field read, answered from the entry record's `word`.
    pub(super) fn entry_field_read(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
        read: &NamedRead,
        word: u32,
    ) -> Option<bool> {
        let exit = self.guard_exit(state, pc as u32);
        let held = HeldRead {
            entry_word: Some(word),
            ..HeldRead::default()
        };
        let bits = self.field_value(state, (read.base, read.lookup), &[], held, exit)?;
        // A register's `length` read is an int32 to the facts (`osr_compile::observed_reads`).
        if read.register.is_some() && super::super::reads_length(self.inputs.program, instruction) {
            let integer = is_int_tagged(&mut self.builder, bits);
            emit_js_guard(&mut self.builder, integer, exit);
            let int = self.raw_unary(Unary::Narrow(Lane::I32), bits);
            self.set_int(state, read.destination, int);
        } else {
            self.set_tagged(state, read.destination, bits);
        }
        Some(true)
    }

    /// A direct array's `length` is its record's, an int32. Whether the read was one, and is lowered.
    pub(super) fn direct_array_length(
        &mut self,
        state: &mut State,
        pc: usize,
        read: &NamedRead,
        (first, rest): (&(Atom, u16), &[(Atom, u16)]),
        exit: ir::Block,
    ) -> bool {
        if let (Some(register), [], None, None) = (read.register, rest, read.sink, read.completes)
            && super::super::names_length(self.inputs.program, first.0)
        {
            let length = self.length_read(state, pc, register, *first, exit, None);
            self.set_int(state, read.destination, length);
            return true;
        }
        false
    }

    /// A chain's read: the value `field_value` reads through the chain's sites `parts`, the sink's store and the
    /// completion or definition the read makes of it.
    pub(super) fn chain_field_read(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
        read: &NamedRead,
        (parts, field): (&[(Atom, u16)], Option<(Option<Register>, Atom)>),
        exit: ir::Block,
    ) -> Option<bool> {
        let known = field.and_then(|(owner, atom)| {
            state
                .proofs
                .fields
                .iter()
                .copied()
                .find(|field| field.owner == owner && field.atom == atom)
        });
        #[cfg(test)]
        if known.is_some() {
            record_field_forward(parts[0].1);
        }
        let held = HeldRead {
            known: known.map(|field| field.value),
            ..HeldRead::default()
        };
        let value = self.field_value(state, (read.base, read.lookup), parts, held, exit)?;
        if let Some((atom, site)) = read.sink {
            self.sink_store(state, read.sink_owner, (atom, site), value, exit)?;
        }
        if let Some(record) = read.completes {
            self.return_value(record, value);
            return Some(false);
        }
        self.define_field_read(
            state,
            pc,
            instruction,
            value,
            (field, parts.len() == 1, known),
            exit,
        );
        Some(true)
    }

    /// The value `base`'s lookup reads through `links`, the sites of its chain: one `GetField`
    /// row under the plans their caches proved, or the value `held` already has. A guard of it
    /// that fails leaves through `exit`.
    pub(super) fn field_value(
        &mut self,
        state: &mut State,
        (base, lookup): (quench_runtime::bytecode::FieldBase, FieldLookup),
        links: &[(Atom, u16)],
        held: HeldRead,
        exit: ir::Block,
    ) -> Option<ir::Value> {
        let mut inputs: Vec<LinkInput> = links.iter().map(|link| self.link_input(*link)).collect();
        if let Some(first) = inputs.first_mut() {
            first.probed |= self.inherited_off_record(state, base, &first.loads);
        }
        let folds = self
            .division()
            .folds(quench_runtime::staged::division::INHERITED_FIELD);
        if folds {
            field_plans::embed_inherited(&inputs, &mut self.effects.stable);
        }
        with_read_plan(&inputs, (folds, held.known.is_some()), |plans| {
            let edges = frame::Edges::ValueGuarded { miss: exit };
            match self.field_step(
                state,
                edges,
                quench_runtime::staged::Operation::GetField {
                    base,
                    lookup,
                    destination: 0,
                },
                (plans, held),
            ) {
                quench_runtime::staged::Step::Value(value) => Some(value),
                _ => None,
            }
        })
    }

    /// A chain link's site, with the loads its cache proved and whether its misses probe.
    pub(super) fn link_input(&self, (atom, site): (Atom, u16)) -> LinkInput {
        let loads = site_loads(self.inputs.fields, site)
            .cloned()
            .unwrap_or_default();
        let probed = self.probes_field_misses(&loads);
        LinkInput {
            atom,
            site,
            loads,
            probed,
        }
    }

    /// The `length` read through `read` of the value `register` holds, as an int32: a direct
    /// array's from its record (`emit_array_length_read`), a flat string's from its own
    /// (`string_length`), any other's the VM's read, which leaves through `exit` where it
    /// misses or is not an int32.
    /// The `length` read at `pc` of `register`: a typed array a loop's entry proved
    /// (`hoist_arrays`) has the view's element count, which no store in the loop resizes, so the
    /// read is that word, as C's length is; any other base is `array_length`'s. On the entry
    /// edge of `entering`, only a view that edge already proved counts (captures are proved
    /// after the invariant reads).
    pub(super) fn length_read(
        &mut self,
        state: &mut State,
        pc: usize,
        register: Register,
        read: (Atom, u16),
        exit: ir::Block,
        entering: Option<usize>,
    ) -> ir::Value {
        if let Some(string) = self
            .loop_string(pc, Some(register))
            .filter(|string| entering != Some(string.header))
        {
            return self.held_length(string);
        }
        let proved = |array: &LoopArray| {
            matches!(array.views, ElementViews::Typed(_))
                && (entering != Some(array.header)
                    || !matches!(array.source, ArraySource::Capture(_)))
        };
        if let Some(array) = self.loop_array(pc, Some(register)).filter(proved) {
            let (_, count) = self.hoisted_view(array);
            let fits =
                self.raw_compare_imm(Relation::UnsignedLessEqual, count, i64::from(i32::MAX));
            emit_js_guard(&mut self.builder, fits, exit);
            return self.raw_unary(Unary::Narrow(Lane::I32), count);
        }
        self.array_length(state, register, read, exit)
    }

    pub(super) fn array_length(
        &mut self,
        state: &mut State,
        register: Register,
        read: (Atom, u16),
        exit: ir::Block,
    ) -> ir::Value {
        let base = self.tagged(state, register);
        let generic = cold_block(&mut self.builder);
        let join = self.builder.create_block();
        let length = self.builder.append_block_param(join, types::I32);
        let native = super::super::emit_array_length_read(
            &mut self.builder,
            self.values.payload,
            base,
            generic,
        );
        self.goto(join, &[native]);
        self.builder.switch_to_block(generic);
        let probe = cold_block(&mut self.builder);
        let string = self.string_length(base, probe);
        self.goto(join, &[string]);
        self.builder.switch_to_block(probe);
        let (atom, site) = read;
        let probe = quench_runtime::staged::Operation::FieldGetHost {
            object: base,
            atom,
            site,
        };
        let quench_runtime::staged::Step::Value(value) = self.field_step(
            state,
            frame::Edges::ValueGuarded { miss: exit },
            probe,
            (&LanePlans::NONE, HeldRead::default()),
        ) else {
            unreachable!("the lane's field read is a host call")
        };
        let integer = is_int_tagged(&mut self.builder, value);
        emit_js_guard(&mut self.builder, integer, exit);
        let int = self.raw_unary(Unary::Narrow(Lane::I32), value);
        self.goto(join, &[int]);
        self.builder.switch_to_block(join);
        length
    }

    /// Whether the read `instruction` makes has an own-field entry to fold: a read of prototype
    /// holders only (a method of an array, a `Map`) proves no record at entry, which such a
    /// receiver would fail at every run, and asks the VM's entries on a guard miss instead.
    pub(super) fn reads_own_field(&self, instruction: WideInstruction) -> bool {
        let Some(FieldLookup::Atom { cache_site, .. }) = instruction.field_lookup() else {
            return true;
        };
        site_loads(self.inputs.fields, cache_site)
            .is_none_or(|loads| loads.iter().any(|load| load.holder.is_none()))
    }

    /// Whether `register`, whose type no object proof covers, may hold a receiver the object
    /// table has no record of (a `Map`'s, a `Set`'s) at a read of inherited constants: its miss
    /// would leave at every entry, so it asks the VM's proved inherited entry instead.
    pub(super) fn inherited_off_record(
        &self,
        state: &State,
        base: quench_runtime::bytecode::FieldBase,
        shapes: &[NativeFieldLoad],
    ) -> bool {
        shapes.iter().any(|load| load.inherited.is_some())
            && base.register_index().is_some_and(|register| {
                !state.proofs.receivers.contains(&register)
                    && !state.values[usize::from(register)]
                        .value
                        .ty
                        .is_direct_object_family()
            })
    }

    /// Whether a read of these shapes asks the VM's caches on a guard miss rather than leaves.
    pub(super) fn probes_field_misses(&self, shapes: &[NativeFieldLoad]) -> bool {
        self.flow.left_here || self.left_a_field_read() || NativeFieldLoad::probes_misses(shapes)
    }

    /// Whether a previous body left at some field read of this unit: its shapes were not all
    /// seen when it was planned, so every read now asks the VM's caches on a guard miss rather
    /// than leave, as this unit's other reads would leave one recompile at a time.
    pub(super) fn left_a_field_read(&self) -> bool {
        self.inputs.generic.iter().any(|pc| {
            self.inputs
                .unit
                .instructions
                .get(*pc)
                .is_some_and(|instruction| {
                    matches!(
                        crate::compiled::performed(instruction),
                        Some(quench_runtime::staged::Operation::GetField { .. })
                    )
                })
        })
    }

    /// Word `word` of the loop's entry record (`frame_fields::entry_record_word`).
    pub(super) fn loop_entry_word(&mut self, word: u32) -> ir::Value {
        frame_fields::entry_record_word(&mut self.builder, self.values.payload, word)
    }

    /// A dominating proof of `owner`'s object (`headers::object_header`).
    pub(super) fn object_header(
        &mut self,
        state: &mut State,
        owner: Option<Register>,
        read: bool,
        exit: ir::Block,
    ) -> ObjectHeader {
        let entry = self.flow.entry.as_ref().expect("entry facts");
        headers::object_header(
            &mut self.builder,
            &mut self.values.registers,
            state,
            (entry, self.values.payload),
            owner,
            read,
            exit,
        )
    }

    pub(super) fn set_field(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<bool> {
        let source = instruction.register_a();
        if source >= self.inputs.unit.registers
            || instruction.writes_current_this()
            || instruction.returns_from_frame()
        {
            return None;
        }
        let register = self.store_owner(pc, instruction)?;
        let carried = match self
            .loops
            .loop_fields
            .iter()
            .find(|field| field.stores.contains(&pc))
        {
            Some(field) => Some(*self.hoists.hoisted.get(&field.reads[0])?),
            None => None,
        };
        let exit = self.guard_exit(state, pc as u32);
        let carried_int = self.carried_source(state, source, carried, exit);
        let ty = state.values[usize::from(source)].value.ty;
        let operation = set_field_operation(instruction, source, register);
        // A store a previous body left at may add its property (`compiled::field_add_in_lane`),
        // which changes the object's shape and may move the property arena: every proof of
        // an object retires, as another register may name it, and `this`'s facts are read
        // again.
        // The site's own shapes still store in place first: a body that left here once (before
        // the site cached a shape, say) keeps its arms, and only their miss adds.
        if self.inputs.generic.contains(&pc) && self.analysis.completion.status_and_pc() {
            return self.add_site_store(state, instruction, operation, ty, exit);
        }
        let (atom, site) = (instruction.atom_index(), instruction.cache_site_index());
        let slot = self.projected_slot(state, pc, (register, ty));
        if slot.is_some() {
            state.proofs.write_field(atom);
            self.store_step(
                state,
                operation,
                (
                    StorePlan::Entry,
                    HeldRead {
                        slot,
                        ..HeldRead::default()
                    },
                ),
                exit,
            )?;
        } else {
            self.site_store(state, operation, (atom, site, ty), exit)?;
        }
        if let Some(read) = carried {
            self.carry_store(state, source, (read, carried_int));
        }
        Some(true)
    }

    /// The value a carried field's store stores, in the representation its loop-carried read holds: the int32 or Number
    /// view of `source`, where the read is unboxed.
    pub(super) fn carried_source(
        &mut self,
        state: &mut State,
        source: Register,
        carried: Option<LoopRead>,
        exit: ir::Block,
    ) -> Option<ir::Value> {
        carried
            .filter(|read| read.representation == Representation::Int32)
            .map(|_| self.int(state, source, exit))
            .or_else(|| {
                carried
                    .filter(|read| read.representation == Representation::Float64)
                    .map(|_| self.number(state, source, exit))
            })
    }

    /// A store a previous body left at, which may add its property: the site's own shapes still store in place, and only
    /// their miss adds (`StoreJoin::Add`).
    pub(super) fn add_site_store(
        &mut self,
        state: &mut State,
        instruction: WideInstruction,
        operation: quench_runtime::staged::Operation<ir::Value, EmitProof>,
        ty: Type,
        exit: ir::Block,
    ) -> Option<bool> {
        let (arms, _) = self.site_store_plan(instruction.cache_site_index(), ty);
        let admitted = (!arms.is_empty())
            .then(|| self.store_atom_admitted(state, instruction.atom_index(), exit));
        state.proofs.write_field(instruction.atom_index());
        self.store_step(
            state,
            operation,
            (
                StorePlan::of(&arms, StoreJoin::Add),
                HeldRead {
                    admitted,
                    ..HeldRead::default()
                },
            ),
            exit,
        )?;
        self.after_store(state, StoreJoin::Add);
        Some(true)
    }

    /// The loop-carried variable of the field a store writes takes the stored value: the int32
    /// view proved before the store where the carried read is unboxed, else the tagged word.
    pub(super) fn carry_store(
        &mut self,
        state: &mut State,
        source: Register,
        (read, int): (LoopRead, Option<ir::Value>),
    ) {
        let bits = int.unwrap_or_else(|| self.tagged(state, source));
        self.builder.def_var(read.value, bits);
        #[cfg(test)]
        if read.representation == Representation::Int32 {
            LOOP_INT32_PHIS.with(|count| count.set(count.get() + 1));
        }
    }

    /// The object `instruction` stores to: a register, or the fixed `this` for `None`; `None`
    /// for a register the unit does not have.
    pub(super) fn store_owner(
        &self,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<Option<Register>> {
        let register = if let Some(register) = instruction.field_store_register() {
            Some(register)
        } else if let Some(super::super::lane_unit::Origin::Inlined { frame, .. }) =
            self.inputs.unit.origins.get(pc)
        {
            Some(self.inputs.unit.frames[*frame].receiver)
        } else {
            None
        };
        (!register.is_some_and(|register| register >= self.inputs.unit.registers))
            .then_some(register)
    }

    /// The slot a loop's entry projected for the int32 store at `pc` (`LoopStore`), where the
    /// store's object is the record the projection addresses.
    pub(super) fn projected_slot(
        &self,
        state: &State,
        pc: usize,
        (register, ty): (Option<Register>, Type),
    ) -> Option<LoopStore> {
        self.loops.loop_stores.get(&pc).copied().filter(|slot| {
            ty.is_subtype(slot.domain)
                && state.proofs.headers[state.header_index(register)]
                    .is_some_and(|header| header.record == slot.header.record)
        })
    }

    /// The named store of `operation` through its site's plan: `ty` is the stored value's type,
    /// and the site's own shapes, binding and completion decide how it writes (`site_store_plan`).
    pub(super) fn site_store(
        &mut self,
        state: &mut State,
        operation: quench_runtime::staged::Operation<ir::Value, EmitProof>,
        (atom, site, ty): (Atom, u16, Type),
        exit: ir::Block,
    ) -> Option<()> {
        let (arms, join) = self.site_store_plan(site, ty);
        let plan = StorePlan::of(&arms, join);
        let (admitted, split) = if !arms.is_empty() || join == StoreJoin::Bound {
            let (admitted, split) = self.store_atom_admission(state, atom, exit);
            (Some(admitted), split.filter(|_| !arms.is_empty()))
        } else {
            (None, None)
        };
        // A store whose one arm is an ahead image's layout (`StoreArm::layout`) is of the class the closed world
        // gives its site: a miss leaves, so the layout's proof holds past the store.
        let layout = matches!(&arms[..], [arm] if arm.layout);
        let leaves = join == StoreJoin::Host && (self.store_leaves() || layout);
        state.proofs.write_field(atom);
        self.store_step(
            state,
            operation,
            (
                plan,
                HeldRead {
                    admitted,
                    split,
                    leaves,
                    ..HeldRead::default()
                },
            ),
            exit,
        )?;
        if leaves {
            return Some(());
        }
        self.after_store(state, join);
        Some(())
    }

    /// The store of `value`, a word no register names, to the sink field `atom` of `owner`'s
    /// object (`this` for `None`) that a nested lookup writes (`FieldSite::sink`), through its
    /// site's plan. It is the only store of a value with no register, so it runs the row's word
    /// form (`Operation::StoreField`).
    pub(super) fn sink_store(
        &mut self,
        state: &mut State,
        owner: Option<Register>,
        (atom, site): (Atom, u16),
        value: ir::Value,
        exit: ir::Block,
    ) -> Option<()> {
        let operation = quench_runtime::staged::Operation::StoreField {
            base: owner,
            value,
            fact: Type::ANY,
            atom,
            site,
        };
        self.site_store(state, operation, (atom, site, Type::ANY), exit)
    }

    /// The in-place arms and the VM's completion of a store of a value of type `ty` through
    /// `site`, which the row runs (`StorePlan::of`): one arm for each of the site's own shapes
    /// whose layout the plan admits and whose slot the value's type fits or widens by a test
    /// (`StoreArm::of`); the VM's own-field hit where no arm takes the store, through the slot
    /// the entry bound for the site where there is one, with no arm whose test the value's type
    /// never passes; and in a body that completes through
    /// the VM's polymorphic entries (`status_and_pc`) a site of several shapes ends in its
    /// adding entry.
    pub(super) fn site_store_plan(&self, site: u16, ty: Type) -> (Vec<StoreArm>, StoreJoin) {
        let own: Vec<&NativeFieldLoad> = site_loads(self.inputs.fields, site)
            .into_iter()
            .flatten()
            .filter(|load| load.holder.is_none())
            .collect();
        let bound = self
            .flow
            .entry
            .as_ref()
            .is_some_and(|entry| entry.fields.iter().any(|(known, _)| *known == site));
        let arms = own
            .iter()
            .filter(|load| load.valid())
            .filter_map(|load| {
                StoreArm::of_rep(
                    (load.shape, load.slot),
                    load.ty,
                    ty,
                    (
                        load.raw_double,
                        quench_runtime::staged::Form::of(load.storage, load.storage_len),
                    ),
                )
                .map(|arm| {
                    if load.image_layout() {
                        arm.as_layout()
                    } else {
                        arm
                    }
                })
            })
            // An arm whose test no value of `ty` passes would take its shape's store and miss: a
            // shape the image guessed once per stored class (`ahead_images::fields`) keeps the
            // class the value may be.
            .filter(|arm: &StoreArm| arm.holds.is_none_or(|holds| holds.is_subtype(ty)))
            .collect();
        let join = if own.len() > 1 && self.analysis.completion.status_and_pc() {
            StoreJoin::Add
        } else if bound {
            StoreJoin::Bound
        } else {
            StoreJoin::Host
        };
        (arms, join)
    }
}
