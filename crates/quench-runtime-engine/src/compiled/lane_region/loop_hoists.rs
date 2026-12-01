use super::*;

impl Lowering<'_, '_> {
    /// One invariant read of the loop at `header`, made on its entry edge: its value, the type and representation its
    /// loop holds it in, and the stores of a field the loop carries.
    pub(super) fn hoist_read(
        &mut self,
        state: &mut State,
        header: usize,
        read: InvariantRead,
        reads: &[InvariantRead],
        boundaries: &BitSet,
    ) {
        let InvariantRead { pc, owner, .. } = read;
        let instruction = self.inputs.unit.instructions[pc];
        if self.hoisted_by_enclosing_loop(pc, owner) {
            return;
        }
        let field = self
            .loops
            .loop_fields
            .iter()
            .position(|field| field.reads[0] == pc);
        let exit = self.guard_exit(state, header as u32);
        let site = HoistSite {
            pc,
            instruction,
            owner,
            field,
            exit,
            header,
        };
        let Some((value, int32)) = self.hoist_value(state, &site, read, reads, boundaries) else {
            return;
        };
        let (int32, number) = self.carried_kind(&site, int32, boundaries);
        if int32 {
            let integer = is_int_tagged(&mut self.builder, value);
            emit_js_guard(&mut self.builder, integer, exit);
        }
        let ty = self.hoisted_type(&site, value, (int32, number), boundaries);
        let (variable, representation) = self.hoisted_variable(state, value, (int32, number), exit);
        let receiver = self.hoisted_receiver(state, &site);
        let object_header = self.hoist_field_stores(state, &site, receiver, (int32, number));
        let read = LoopRead {
            value: variable,
            ty,
            representation,
            receiver,
            header: object_header,
            step: None,
        };
        if let Some(index) = field {
            for pc in &self.loops.loop_fields[index].reads {
                self.hoists.hoisted.insert(*pc, read);
            }
        } else {
            self.hoists.hoisted.insert(pc, read);
        }
    }

    /// The value an invariant read makes on the entry edge, and whether it is an int32; `None` where the read does not hoist.
    pub(super) fn hoist_value(
        &mut self,
        state: &mut State,
        site: &HoistSite,
        read: InvariantRead,
        reads: &[InvariantRead],
        boundaries: &BitSet,
    ) -> Option<(ir::Value, bool)> {
        let (pc, instruction, exit) = (site.pc, site.instruction, site.exit);
        if !matches!(
            crate::compiled::performed(instruction),
            Some(quench_runtime::staged::Operation::LoadCapture { .. })
        ) {
            return self.hoist_field_value(state, site);
        }
        let admitted_callee = self
            .admitted_callee_read(state, pc, reads, boundaries, exit, read.callee)
            .ok()?;
        let value = self.load_capture(
            state,
            pc,
            instruction,
            exit,
            admitted_callee,
            if read.rooted {
                RootedRead::OnEntry
            } else {
                RootedRead::No
            },
        );
        let int32 =
            self.capture_int32_use(pc, boundaries) || self.capture_observed_int(instruction);
        Some((value, int32))
    }

    /// The value a named field read makes on the entry edge, and whether it is an int32.
    pub(super) fn hoist_field_value(
        &mut self,
        state: &mut State,
        site: &HoistSite,
    ) -> Option<(ir::Value, bool)> {
        let Some(FieldLookup::Atom {
            atom,
            base,
            cache_site,
        }) = site.instruction.field_lookup()
        else {
            return None;
        };
        let register = site.owner.or_else(|| base.register_index());
        // A `length` read is made once, natively where its base is a direct array.
        match register.filter(|_| super::super::names_length(self.inputs.program, atom)) {
            Some(register) => {
                let length = self.length_read(
                    state,
                    site.pc,
                    register,
                    (atom, cache_site),
                    site.exit,
                    Some(site.header),
                );
                Some((int_tagged(&mut self.builder, length), true))
            }
            None => {
                let base = register.map_or(
                    quench_runtime::bytecode::FieldBase::THIS,
                    quench_runtime::bytecode::FieldBase::register,
                );
                let lookup = FieldLookup::Atom {
                    atom,
                    base,
                    cache_site,
                };
                let value = self.field_value(
                    state,
                    (base, lookup),
                    &[(atom, cache_site)],
                    HeldRead::default(),
                    site.exit,
                )?;
                Some((
                    value,
                    field_reads::int32_read(
                        self.inputs.program,
                        self.inputs.fields,
                        site.instruction,
                    ),
                ))
            }
        }
    }

    /// Whether the read is an int32 or a Number: a carried field is an int32 where every store of it is, a Number where
    /// it is not and the stores carry one. Others keep `int32`.
    pub(super) fn carried_kind(
        &self,
        site: &HoistSite,
        int32: bool,
        boundaries: &BitSet,
    ) -> (bool, bool) {
        let Some(index) = site.field else {
            return (int32, false);
        };
        let int32 = self.loops.loop_fields[index].stores.iter().all(|store| {
            self.analysis
                .facts
                .before(
                    *store,
                    self.inputs.unit.instructions[*store].register_a(),
                    &self.inputs.unit.instructions,
                    boundaries,
                    &self.inputs.program.constants,
                    &writes,
                    self.analysis.native_calls,
                )
                .is_int32()
        });
        let number = !int32
            && self.carries_number(&self.loops.loop_fields[index], site.instruction, boundaries);
        (int32, number)
    }

    /// The type the loop holds the read in: an int32 or a Number, else the callee its closure is admitted to be.
    pub(super) fn hoisted_type(
        &mut self,
        site: &HoistSite,
        value: ir::Value,
        (int32, number): (bool, bool),
        boundaries: &BitSet,
    ) -> Type {
        if int32 {
            return Type::INT32;
        }
        if number {
            return Type::NUMBER;
        }
        // This is a candidate, never a proof from source syntax. Admit the
        // loaded closure on the same entry edge that already hoists its
        // immutable read. A failed admission exits before loop effects.
        let target = self
            .inputs
            .unit
            .markers
            .iter()
            .enumerate()
            .find_map(|(frame, marker)| {
                self.supplies_callee(site, frame, *marker, boundaries)
                    .then_some(self.inputs.unit.frames[frame].target)
            });
        let Some(target) = target else {
            return Type::ANY;
        };
        let (matched, admitted) = match target.callee {
            CalleeBinding::Function => (
                self.function_binding(value, target.function),
                Type::function_body(target.function),
            ),
            CalleeBinding::Identity(identity)
            | CalleeBinding::Forwarded {
                callee: identity, ..
            } => (
                self.is_identity(value, identity),
                Type::function(identity).expect("admitted callee locator"),
            ),
        };
        emit_js_guard(&mut self.builder, matched, site.exit);
        admitted
    }

    /// Whether the call of `frame`, marked at `marker`, supplies the callee the read at `site` loads.
    pub(super) fn supplies_callee(
        &self,
        site: &HoistSite,
        frame: usize,
        marker: usize,
        boundaries: &BitSet,
    ) -> bool {
        let (pc, instruction) = (site.pc, site.instruction);
        let call = self.inputs.unit.frames[frame];
        if !matches!(
            crate::compiled::performed(instruction),
            Some(quench_runtime::staged::Operation::LoadCapture { .. })
        ) {
            return invariant_callee_read(self.inputs.unit, [pc], frame, boundaries) == Some(pc);
        }
        // Preserve the existing caller-capture admission, including
        // function-bound alternatives. Hoisting a callee's own
        // captures additionally requires the monomorphic proof below.
        let destination = instruction.result_register();
        marker > pc
            && call.callee_register == destination
            && (call.target.callee == CalleeBinding::Function
                || (call.alternative.is_none()
                    && !self
                        .inputs
                        .unit
                        .frames
                        .iter()
                        .any(|other| other.alternative == Some(marker))))
            && !self.inputs.unit.instructions[pc + 1..marker]
                .iter()
                .any(|instruction| writes(*instruction).contains(&destination))
    }

    /// The variable the loop holds the read in, defined from `value` in the representation its kind takes.
    pub(super) fn hoisted_variable(
        &mut self,
        state: &mut State,
        value: ir::Value,
        (int32, number): (bool, bool),
        exit: ir::Block,
    ) -> (Variable, Representation) {
        let representation = if int32 {
            Representation::Int32
        } else if number {
            Representation::Float64
        } else {
            Representation::Tagged
        };
        let raw = match representation {
            Representation::Int32 => self.raw_unary(Unary::Narrow(Lane::I32), value),
            Representation::Float64 => frame::number_word(&mut self.builder, state, value, exit),
            _ => value,
        };
        let variable = self.builder.declare_var(match representation {
            Representation::Int32 => types::I32,
            Representation::Float64 => types::F64,
            _ => types::I64,
        });
        self.builder.def_var(variable, raw);
        (variable, representation)
    }

    /// The receiver and its type that a hoisted field read's entry proof holds.
    pub(super) fn hoisted_receiver(
        &self,
        state: &State,
        site: &HoistSite,
    ) -> Option<(Register, Type)> {
        if !matches!(
            crate::compiled::performed(site.instruction),
            Some(quench_runtime::staged::Operation::GetField { .. })
        ) {
            return None;
        }
        match site.instruction.field_lookup() {
            Some(FieldLookup::Atom { base, .. }) => site
                .owner
                .or_else(|| base.register_index())
                .map(|owner| (owner, state.values[usize::from(owner)].value.ty)),
            _ => None,
        }
    }

    /// The stores of the field the read carries, each with the binding the entry bound for its site, where the read is
    /// an int32 or a Number.
    pub(super) fn hoisted_stores(
        &self,
        field: Option<usize>,
        (int32, number): (bool, bool),
    ) -> smallvec::SmallVec<[(usize, Option<FieldSlotBinding>); INLINE_FIELD_BINDINGS]> {
        field
            .into_iter()
            .flat_map(|index| self.loops.loop_fields[index].stores.iter())
            .filter_map(|store| {
                if !int32 && !number {
                    return None;
                }
                let site = self.inputs.unit.instructions[*store].cache_site_index();
                let binding = self
                    .flow
                    .entry
                    .as_ref()?
                    .fields
                    .iter()
                    .find_map(|(known, binding)| (*known == site).then_some(*binding));
                Some((*store, binding))
            })
            .collect()
    }

    /// Admits the stores of the carried field the loop makes through its receiver, on the entry edge; the receiver's
    /// object header, where it has stores.
    pub(super) fn hoist_field_stores(
        &mut self,
        state: &mut State,
        site: &HoistSite,
        receiver: Option<(Register, Type)>,
        kind: (bool, bool),
    ) -> Option<ObjectHeader> {
        let stores = self.hoisted_stores(site.field, kind);
        let object_header = if !stores.is_empty() {
            receiver.map(|(owner, _)| self.object_header(state, Some(owner), false, site.exit))
        } else {
            None
        };
        if let (Some((owner, _)), Some(object_header)) = (receiver, object_header) {
            let object = self.tagged(state, owner);
            for (store, binding) in stores {
                self.hoist_store(
                    state,
                    site,
                    (store, binding),
                    (object, object_header),
                    kind.1,
                );
            }
        }
        object_header
    }

    /// Admits the slot writes and the atom of a carried field's store: a Number's through its raw doubles, else int32 writes.
    pub(super) fn admit_carried_store(
        &mut self,
        state: &mut State,
        instruction: WideInstruction,
        binding: &mut FieldSlotBinding,
        number: bool,
        exit: ir::Block,
    ) {
        if number {
            // The slot keeps raw doubles, which the carried Number stores as they are.
            let shape = self.raw_unary(Unary::ZeroExtend(Lane::I64), binding.receiver);
            let slot = binding.slot.read(&mut self.builder);
            self.admit_slot_writes_as((shape, slot), Type::NUMBER, true, exit);
        } else {
            self.admit_field_writes(binding, Type::INT32, exit);
        }
        let allowed = self.store_atom_admitted(state, instruction.atom_index(), exit);
        emit_js_guard(&mut self.builder, allowed, exit);
    }

    /// Admits one store of a carried field on the entry edge: its slot's writes, its atom, and the address it stores
    /// through, which the loop's stores take (`LoopStore`).
    pub(super) fn hoist_store(
        &mut self,
        state: &mut State,
        site: &HoistSite,
        (store, binding): (usize, Option<FieldSlotBinding>),
        (object, object_header): (ir::Value, ObjectHeader),
        number: bool,
    ) {
        let exit = site.exit;
        let instruction = self.inputs.unit.instructions[store];
        let cache_site = instruction.cache_site_index();
        let mut binding = binding.unwrap_or_else(|| {
            emit_js_field_binding(
                &mut self.builder,
                self.values.payload,
                cache_site,
                exit,
                None,
            )
        });
        self.admit_carried_store(state, instruction, &mut binding, number, exit);
        let packed = self.builder.create_block();
        let packed_address = self.builder.append_block_param(packed, types::I64);
        let done = self.builder.create_block();
        let address = self.builder.append_block_param(done, types::I64);
        let (arena_address, _) = emit_js_cached_field_slot(
            &mut self.builder,
            self.values.payload,
            object,
            cache_site,
            false,
            exit,
            Some(binding),
            Some(object_header),
            Some(packed),
        );
        self.goto(done, &[arena_address]);
        self.builder.switch_to_block(packed);
        if number {
            // A packed record holds narrow values, never a double: the loop runs in the lane.
            self.goto(exit, &[]);
        } else {
            self.goto(done, &[packed_address]);
        }
        self.builder.switch_to_block(done);
        let packed_range = site.field.and_then(|index| {
            let field = &self.loops.loop_fields[index];
            field
                .stores
                .iter()
                .position(|pc| *pc == store)
                .and_then(|index| field.store_ranges[index])
        });
        let domain = if number { Type::NUMBER } else { Type::INT32 };
        self.loops.loop_stores.insert(
            store,
            LoopStore {
                header: object_header,
                address,
                packed_range,
                domain,
            },
        );
    }

    /// Nested sites retain callee coordinates; atom operands are already renamed by lane_unit.
    pub(super) fn field_base(
        &self,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<quench_runtime::bytecode::FieldBase> {
        use quench_runtime::bytecode::FieldBase;
        match instruction.field_lookup()? {
            FieldLookup::Atom { base, .. } => Some(base),
            FieldLookup::Site(index) => {
                let base = self.inputs.program.field_sites.get(index)?.base;
                match self.inputs.unit.origins.get(pc)? {
                    super::super::lane_unit::Origin::Inlined { frame, .. } => {
                        let frame = self.inputs.unit.frames[*frame];
                        Some(FieldBase::register(if base == FieldBase::THIS {
                            frame.receiver
                        } else {
                            frame.base.checked_add(base.register_index()?)?
                        }))
                    }
                    _ => Some(base),
                }
            }
        }
    }

    /// The double view of `array`'s backing `bits`, defined as the array's values and length variables.
    fn hoist_double_view(
        &mut self,
        array: LoopArray,
        bits: ir::Value,
        variables: ArrayVariables,
        exit: ir::Block,
    ) {
        let (values, length) = super::super::emit_double_array_view(
            &mut self.builder,
            self.values.payload,
            bits,
            array.writable,
            exit,
        );
        self.builder.def_var(variables.values, values);
        self.builder.def_var(variables.length, length);
    }

    /// Prove the views of the arrays the loop at `header` indexes without redefining them, on
    /// its entering edge; a base that is no such array leaves at the header.
    pub(super) fn hoist_arrays(&mut self, state: &mut State, header: usize, captured: bool) {
        let arrays: Vec<LoopArray> = self
            .loops
            .loop_arrays
            .iter()
            .copied()
            .filter(|array| {
                array.header == header
                    && matches!(array.source, ArraySource::Capture(_)) == captured
            })
            .collect();
        if arrays.is_empty() {
            return;
        }
        let exit = self.guard_exit(state, header as u32);
        for array in arrays {
            let Some(bits) = self.hoisted_array_bits(state, array) else {
                continue;
            };
            let variables = self.array_variables(array);
            self.builder.def_var(variables.bits, bits);
            match array.views {
                ElementViews::Dense => self.hoist_dense_view(array, bits, variables, exit),
                ElementViews::Typed(_) => {
                    self.hoist_typed_array(state, array, bits, variables, exit)
                }
                ElementViews::Double => self.hoist_double_view(array, bits, variables, exit),
            }
        }
    }

    /// The dense view of the array `bits` holds, proved on the loop's entering edge: its backing's others, and the
    /// prototypes' lack of an index where the loop searches.
    pub(super) fn hoist_dense_view(
        &mut self,
        array: LoopArray,
        bits: ir::Value,
        variables: ArrayVariables,
        exit: ir::Block,
    ) {
        let view = super::super::emit_dense_array_view(
            &mut self.builder,
            self.values.payload,
            bits,
            array.writable,
            exit,
        );
        if self.int32_loop(array) {
            // An int32 loop keeps the backing's exact count of others, which is zero: guarded here
            // before any mark, and kept by its int32 stores (`int32_loop`), so the view marks nothing.
            let others = {
                let mut stage = super::super::object_slots::emit(&mut self.builder);
                stage.load_u32(
                    quench_runtime::staged::region::Region::Elements.mutable(),
                    view.values,
                    quench_runtime::tier_surface::OTHERS_FROM_VALUES,
                )
            };
            let none = self.raw_compare_imm(Relation::Equal, others, 0);
            emit_js_guard(&mut self.builder, none, exit);
        } else {
            self.mark_dense_view(array, view, exit);
        }
        self.builder.def_var(variables.values, view.values);
        self.builder.def_var(variables.length, view.length);
        let unproved = self.raw_const(Lane::I32, 0);
        self.builder.def_var(variables.room, unproved);
        self.clear_searched_prototypes(array, variables);
    }

    /// Clears the prototypes of `array` where its loop searches: a search may find an index on a prototype.
    fn clear_searched_prototypes(&mut self, array: LoopArray, variables: ArrayVariables) {
        if (array.header..=array.back).any(|pc| native_calls::searches(&self.hoists.intrinsics, pc))
        {
            self.hoist_prototype_clear(array, variables);
        }
    }

    /// Marks a dense view a loop stores through, and proves a read-only one holds int32s alone.
    pub(super) fn mark_dense_view(
        &mut self,
        array: LoopArray,
        view: DenseArrayView,
        exit: ir::Block,
    ) {
        // Stores through the hoisted view then write the element alone.
        if array.writable {
            super::super::emit_dense_array_uncounted(&mut self.builder, view);
        }
        // A read-only array no store or append of its loop changes, read only as int32s, is
        // proved once here: a backing with others (a non-int32 or a hole) leaves at the entry, so
        // its reads need no tag test (`proved_int_element_read`).
        if self.int_only_array(array) {
            let mut stage = super::super::object_slots::emit(&mut self.builder);
            quench_runtime::staged::elements::int_only_backing(&mut stage, view.values, exit)
                .expect("the emit stage continues past its guards");
            self.hoists.int_only.insert((array.header, array.source));
        }
    }

    /// Proves on the entering edge that the array's prototypes hold no index, in the variable its source keeps.
    pub(super) fn hoist_prototype_clear(&mut self, array: LoopArray, variables: ArrayVariables) {
        let base = self.builder.use_var(variables.bits);
        let held = self.helper_call(LaneHelper::PrototypesHoldNoIndex, &[base]);
        let clear = self.raw_compare_imm(Relation::NotEqual, held, 0);
        let checked = match self.hoists.prototype_clear.get(&array.source).copied() {
            Some(checked) => checked,
            None => {
                let checked = self.builder.declare_var(types::I8);
                self.hoists.prototype_clear.insert(array.source, checked);
                checked
            }
        };
        self.builder.def_var(checked, clear);
    }

    /// The typed view of the array `bits` holds: the one an access before the loop kept, else one proved here.
    pub(super) fn hoist_typed_array(
        &mut self,
        state: &mut State,
        array: LoopArray,
        bits: ir::Value,
        variables: ArrayVariables,
        exit: ir::Block,
    ) {
        let kind = array.views.observed_kind().and_then(NativeKind::new);
        // A view an access before the loop proved and kept for the same register and kind is the loop's.
        let register = match array.source {
            ArraySource::Register(register) => Some(register),
            _ => None,
        };
        let kept = register.zip(kind).and_then(|(register, native)| {
            self.typed_view_of(state, (register, native.kind, array.writable), exit)
        });
        match kept {
            Some(view) => {
                self.builder.def_var(variables.values, view.values);
                self.builder.def_var(variables.length, view.length);
            }
            None => {
                self.hoist_typed_view(
                    ViewAccess {
                        kind,
                        writable: array.writable,
                    },
                    bits,
                    variables,
                    exit,
                );
                if let (Some(register), Some(native)) = (register, kind) {
                    let (values, length) = (
                        self.builder.use_var(variables.values),
                        self.builder.use_var(variables.length),
                    );
                    state.proofs.typed.retain(|view| view.register != register);
                    state.proofs.typed.push(TypedProof {
                        register,
                        kind: native.kind,
                        values,
                        length,
                        writable: array.writable,
                        kept: false,
                    });
                }
            }
        }
    }

    /// The tagged value of `array`'s source on the loop's entry edge: its register's, or its
    /// hoisted capture read's (none where that read was not hoisted tagged).
    pub(super) fn hoisted_array_bits(
        &mut self,
        state: &mut State,
        array: LoopArray,
    ) -> Option<ir::Value> {
        match array.source {
            ArraySource::Register(register) => Some(self.tagged(state, register)),
            ArraySource::Capture(pc) => {
                let read = self
                    .hoists
                    .hoisted
                    .get(&pc)
                    .copied()
                    .filter(|read| read.representation == Representation::Tagged)?;
                Some(self.builder.use_var(read.value))
            }
            ArraySource::Field(pc) => {
                Some(self.loop_entry_word(self.inputs.entry_fields.get(pc).copied().flatten()?))
            }
        }
    }

    /// The typed array `bits` holds, proved from its record once on the loop's entering edge
    /// (`prove_typed_view`): a proof that leaves takes the slow arm, where the VM publishes the
    /// record (`LaneHelper::TypedArrayView`) and the proof is made again, leaving at the loop's
    /// entry where it fails still.
    pub(super) fn hoist_typed_view(
        &mut self,
        access: ViewAccess,
        bits: ir::Value,
        variables: ArrayVariables,
        exit: ir::Block,
    ) {
        let publish = cold_block(&mut self.builder);
        let done = self.builder.create_block();
        self.prove_typed_view_into(variables, bits, access, publish);
        self.goto(done, &[]);
        self.builder.switch_to_block(publish);
        self.builder.seal_block(publish);
        let published = self.helper_call(LaneHelper::TypedArrayView, &[bits]);
        let admitted = self.raw_compare_imm(Relation::NotEqual, published, 0);
        emit_js_guard(&mut self.builder, admitted, exit);
        self.prove_typed_view_into(variables, bits, access, exit);
        self.goto(done, &[]);
        self.builder.switch_to_block(done);
        self.builder.seal_block(done);
    }

    /// The proof of the typed array `bits` for `access`, leaving at `miss`, whose view the
    /// array's variables then hold.
    pub(super) fn prove_typed_view_into(
        &mut self,
        variables: ArrayVariables,
        bits: ir::Value,
        access: ViewAccess,
        miss: ir::Block,
    ) {
        let records = self.typed_records();
        let view = prove_typed_view(
            &mut super::super::object_slots::emit(&mut self.builder),
            records,
            bits,
            access,
            miss,
        )
        .expect("the emit stage continues past its guards");
        self.builder.def_var(variables.values, view.values);
        self.builder.def_var(variables.length, view.length);
        if let ViewKind::Dynamic(kind) = view.kind {
            self.builder.def_var(variables.kind, kind);
        }
    }

    pub(super) fn array_variables(&mut self, array: LoopArray) -> ArrayVariables {
        let builder = &mut self.builder;
        let length = if array.views == ElementViews::Dense {
            types::I32
        } else {
            types::I64
        };
        *self
            .loops
            .array_vars
            .entry(array.source)
            .or_insert_with(|| ArrayVariables {
                bits: builder.declare_var(types::I64),
                values: builder.declare_var(types::I64),
                length: builder.declare_var(length),
                kind: builder.declare_var(types::I64),
                room: builder.declare_var(types::I32),
            })
    }

    /// After the element store's helper, which may grow any record array's backing, through
    /// whichever register names it: every dense or double view hoisted around `pc` reads its
    /// backing again (`emit_dense_array_reload`, `emit_double_array_reload`), and its append room is proved again
    /// (`forget_append_rooms`). A typed region's views, which no such store moves, stay.
    pub(super) fn reload_dense_arrays(&mut self, pc: usize) {
        self.forget_append_rooms(pc);
        self.reload_dense_views(pc);
    }

    /// `reload_dense_arrays` after a step that moves no backing and grows none (`pop`, which
    /// shortens one in place): each view reads its count again, and its append room, the
    /// backing's capacity, and its prototypes' proof stay.
    pub(super) fn reload_dense_views(&mut self, pc: usize) {
        let arrays: Vec<LoopArray> = self
            .loops
            .loop_arrays
            .iter()
            .copied()
            .filter(|array| {
                matches!(array.views, ElementViews::Dense | ElementViews::Double)
                    && (array.header..=array.back).contains(&pc)
            })
            .collect();
        for array in arrays {
            // An int-only array has no store or append in its loop (`int_only_array`), so no reload reaches it.
            debug_assert!(
                !self.hoists.int_only.contains(&(array.header, array.source)),
                "a reload of an int-only array"
            );
            let variables = self.array_variables(array);
            let bits = self.builder.use_var(variables.bits);
            if array.views == ElementViews::Double {
                let (values, length) = super::super::emit_double_array_reload(
                    &mut self.builder,
                    self.values.payload,
                    bits,
                );
                self.builder.def_var(variables.values, values);
                self.builder.def_var(variables.length, length);
                continue;
            }
            let (values, length) =
                super::super::emit_dense_array_reload(&mut self.builder, self.values.payload, bits);
            // A grown backing may count its values again; stores through the view keep none. An int32
            // loop's count stays exact (`hoist_arrays`), so its view marks nothing.
            if array.writable && !self.int32_loop(array) {
                super::super::emit_dense_array_uncounted(
                    &mut self.builder,
                    super::super::DenseArrayView {
                        values,
                        length,
                        writable: true,
                        uncounted: false,
                        double: None,
                    },
                );
            }
            self.builder.def_var(variables.values, values);
            self.builder.def_var(variables.length, length);
        }
    }

    /// The hoisted view's elements' address and count.
    pub(super) fn hoisted_view(&mut self, array: LoopArray) -> (ir::Value, ir::Value) {
        let variables = self.array_variables(array);
        (
            self.builder.use_var(variables.values),
            self.builder.use_var(variables.length),
        )
    }

    /// A typed region's hoisted array kind: the site's, which its proof compared once, or the record's.
    pub(super) fn hoisted_kind(&mut self, array: LoopArray) -> ViewKind<ir::Value> {
        match array.views.observed_kind().and_then(NativeKind::new) {
            Some(native) => ViewKind::Static(native),
            None => {
                let variables = self.array_variables(array);
                ViewKind::Dynamic(self.builder.use_var(variables.kind))
            }
        }
    }
}
