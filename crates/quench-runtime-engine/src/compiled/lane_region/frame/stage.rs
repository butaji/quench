//! The lane's `staged::Frame` (`EmitFrame`'s registers, captures, calls and stores): each stage operation the frame answers
//! over the frame's register file and its lowering state, as `frame.rs` describes.

use super::*;

impl quench_runtime::staged::Frame<Emit<'_, '_>> for EmitFrame<'_> {
    type Fact = RegisterFact;
    type Control = ();

    #[inline(always)]
    fn fact(&self, register: Register) -> RegisterFact {
        self.state.values[usize::from(register)]
    }

    #[inline(always)]
    fn register_type(&self, register: Register) -> Option<Type> {
        Some(self.state.values[usize::from(register)].value.ty)
    }

    /// Kept beside the state and applied to the successor the jump's edge reaches (`State::narrow`).
    #[inline(always)]
    fn refine(&mut self, register: Register, ty: Type, edge: quench_runtime::staged::Edge) {
        self.state.refinements.push((edge, register, ty));
    }

    #[inline(always)]
    fn read(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> ir::Value {
        register_read(stage.builder, self.registers, self.state, register)
    }

    #[inline(always)]
    fn tagged(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> ir::Value {
        register_tagged(stage.builder, self.registers, self.state, register)
    }

    #[inline(always)]
    fn write(
        &mut self,
        stage: &mut Emit<'_, '_>,
        register: Register,
        value: ir::Value,
        fact: RegisterFact,
    ) {
        register_define(
            stage.builder,
            self.registers,
            self.written,
            self.state,
            register,
            value,
            fact,
        );
    }

    #[inline(always)]
    fn move_register(
        &mut self,
        stage: &mut Emit<'_, '_>,
        destination: Register,
        source: Register,
    ) -> ir::Value {
        register_copy(
            stage.builder,
            self.registers,
            self.written,
            self.state,
            destination,
            source,
        )
    }

    #[inline(always)]
    fn this(&mut self, stage: &mut Emit<'_, '_>) -> ir::Value {
        stage
            .builder
            .use_var(self.this.expect("a this read has entry facts"))
    }

    /// The entry's `this` and the facts the entry proved of it, kept beside the registers'.
    #[inline(always)]
    fn define_this(&mut self, stage: &mut Emit<'_, '_>, destination: Register, this: ir::Value) {
        register_define(
            stage.builder,
            self.registers,
            self.written,
            self.state,
            destination,
            this,
            RegisterFact::definition(Type::ANY, Representation::Tagged),
        );
        let (index, entry) = (usize::from(destination), self.state.values.len());
        self.state.proofs.headers[index] = self.state.proofs.headers[entry];
        let readable = self.state.proofs.readable.contains(entry);
        self.state.proofs.set_readable(index, readable);
        self.state.proofs.receivers.insert(destination);
    }

    #[inline(always)]
    fn constant(
        &mut self,
        stage: &mut Emit<'_, '_>,
        constant: quench_runtime::staged::Constant,
    ) -> (ir::Value, RegisterFact) {
        let (representation, value) = if let Some(int) = constant.value.as_int() {
            (
                Representation::Int32,
                stage.raw_const(Lane::I32, i64::from(int)),
            )
        } else if let Some(number) = constant.value.as_number() {
            (
                Representation::Float64,
                stage.raw_const(Lane::F64, number.to_bits() as i64),
            )
        } else {
            (
                Representation::Tagged,
                stage.raw_const(
                    Lane::I64,
                    self.roots.embed_heap_identity(constant.value) as i64,
                ),
            )
        };
        let fact = RegisterFact::admit(Fact {
            ty: constant.ty,
            representation,
            binding: BindingTime::Static,
            proof: Proof::Static,
            projection: Projection::Exact,
        })
        .expect("constant's canonical semantic type");
        (value, fact)
    }

    /// A row's slow case: the lane's own helper makes the VM's operation in place (`call_out::vm_step`).
    #[inline(always)]
    fn vm_step(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operation: quench_runtime::staged::CallOut,
        result: Option<Register>,
    ) -> Option<(ir::Value, RegisterFact)> {
        call_out::vm_step(self, stage, operation, result)
    }

    /// A capture read: the site's fast and slow cases (`captures::read_capture`), whose slow case
    /// finds a root's projected binding itself; a miss leaves at the step's miss edge.
    #[inline(always)]
    fn capture_slot(
        &mut self,
        stage: &mut Emit<'_, '_>,
        depth: u16,
        slot: u16,
        _root: bool,
    ) -> Option<(ir::Value, RegisterFact)> {
        let site = self.capture?;
        let Edges::ValueGuarded { miss } = self.edges else {
            return None;
        };
        let value = super::captures::read_capture(
            stage.builder,
            (self.payload, self.helpers),
            site,
            (depth, slot),
            miss,
        );
        Some((
            value,
            RegisterFact::definition(Type::ANY, Representation::Tagged),
        ))
    }

    /// A capture store by the lane's own store, whose refusal leaves at the miss edge
    /// (`captures::store_capture`).
    #[inline(always)]
    fn store_capture(
        &mut self,
        stage: &mut Emit<'_, '_>,
        depth: u16,
        slot: u16,
        value: ir::Value,
    ) -> Option<()> {
        let site = self.capture?;
        let Edges::ValueGuarded { miss } = self.edges else {
            return None;
        };
        super::captures::store_capture(
            stage.builder,
            (self.payload, self.helpers),
            site,
            (depth, slot),
            value,
            miss,
        );
        Some(())
    }

    #[inline(always)]
    fn index_write(
        &mut self,
        stage: &mut Emit<'_, '_>,
        index: ir::Value,
        value: ir::Value,
        proof: EmitProof,
    ) -> Option<()> {
        let EmitProof::Index {
            view,
            absent,
            in_bounds,
        } = proof
        else {
            return None;
        };
        let (address, old) =
            super::super::emit_dense_element(stage.builder, view, index, absent, in_bounds);
        super::super::emit_dense_element_replace(stage.builder, view, address, old, value);
        Some(())
    }

    /// The VM field-store hit, whose false answer leaves at the miss edge.
    #[inline(always)]
    fn field_store_miss(
        &mut self,
        stage: &mut Emit<'_, '_>,
        object: ir::Value,
        atom: u32,
        site: u16,
        value: ir::Value,
        proof: EmitProof,
    ) -> Option<()> {
        calls::field_store_miss(self, stage, object, atom, site, value, proof)
    }

    /// The element store's host helper: its nonzero answer means the store landed.
    #[inline(always)]
    fn index_set_helper(
        &mut self,
        stage: &mut Emit<'_, '_>,
        base: ir::Value,
        key: ir::Value,
        value: ir::Value,
        proof: EmitProof,
    ) -> Option<()> {
        calls::index_set_helper(self, stage, base, key, value, proof)
    }

    /// The interrupt/collection safepoint: a fault-polling body records its poll instruction,
    /// any other leaves at the miss edge when the flag is set.
    #[inline(always)]
    fn safepoint(&mut self, stage: &mut Emit<'_, '_>, proof: EmitProof) -> Option<()> {
        calls::safepoint(self, stage, proof)
    }

    /// An empty object, object or array literal, constant array, closure, template or concatenation: the lane's own allocator.
    #[inline(always)]
    fn allocate_value(
        &mut self,
        stage: &mut Emit<'_, '_>,
        destination: Register,
        allocation: quench_runtime::staged::Allocation,
        proof: EmitProof,
    ) -> Option<ir::Value> {
        calls::allocate_value(self, stage, destination, allocation, proof)
    }

    /// The heap's array and object record tables and collection epoch, read from the dispatch
    /// payload as the lane frame reads them (`LaneFrame::heap_records`). A table the dispatch holds
    /// as zero is absent, which leaves at the miss edge; a row without one takes its call-out.
    #[inline(always)]
    fn heap_records(
        &mut self,
        stage: &mut Emit<'_, '_>,
    ) -> Option<(ir::Value, ir::Value, ir::Value)> {
        let (Edges::ValueGuarded { miss } | Edges::Branch { miss, .. }) = self.edges else {
            return None;
        };
        let at = if self.arrays_fixed {
            quench_runtime::staged::Region::RecordBases.readonly()
        } else {
            quench_runtime::staged::Region::RecordBases.mutable()
        };
        let arrays = quench_runtime::staged::Stage::load_u64(
            stage,
            at,
            self.payload,
            std::mem::offset_of!(super::super::JsStepDispatch, head.array_record_base) as i32,
        );
        let objects = super::super::emit_js_payload_word(
            stage.builder,
            self.payload,
            std::mem::offset_of!(super::super::JsStepDispatch, head.object_record_base),
        );
        let epoch = super::super::emit_js_payload_word(
            stage.builder,
            self.payload,
            std::mem::offset_of!(super::super::JsStepDispatch, head.epoch),
        );
        for table in [arrays, objects] {
            let present = stage.raw_compare_imm(
                quench_runtime::staged::machine::Relation::NotEqual,
                table,
                0,
            );
            super::super::emit_js_guard(stage.builder, present, miss);
        }
        Some((arrays, objects, epoch))
    }

    #[inline(always)]
    fn truthiness(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> Option<ir::Value> {
        let (Edges::Branch { miss, .. } | Edges::ValueGuarded { miss }) = self.edges else {
            unreachable!("truthiness needs a miss edge")
        };
        Some(register_truthiness(
            stage.builder,
            self.registers,
            self.state,
            register,
            (self.payload, self.helpers),
            miss,
        ))
    }

    #[inline(always)]
    fn branch(&mut self, stage: &mut Emit<'_, '_>, condition: ir::Value) {
        let Edges::Branch {
            target, following, ..
        } = self.edges
        else {
            unreachable!("a branch needs both edges")
        };
        stage.branch_if(condition, (target, &[]), (following, &[]));
    }

    #[inline(always)]
    fn jump(&mut self, _stage: &mut Emit<'_, '_>) {
        debug_assert!(matches!(self.edges, Edges::Jump));
    }

    #[inline(always)]
    fn boolean(&mut self, stage: &mut Emit<'_, '_>, holds: ir::Value) -> (ir::Value, RegisterFact) {
        let value = super::boolean_word(stage.builder, holds);
        (
            value,
            RegisterFact::definition(
                Type::language(quench_runtime::ValueType::Boolean),
                Representation::Tagged,
            ),
        )
    }

    /// The activation completes with `register`: by status at the record the lowering made a
    /// site for (`call_frames::complete_activation`), else a Number return of a restartable scalar
    /// entry, which proves the register a Number first.
    #[inline(always)]
    fn ret(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> Option<()> {
        if matches!(self.site, Some(super::call_frames::Site::Return(_))) {
            let value = <Self as quench_runtime::staged::Frame<Emit<'_, '_>>>::tagged(
                self, stage, register,
            );
            return super::call_frames::complete_activation(self, stage, value);
        }
        let Edges::ValueGuarded { miss } = self.edges else {
            return None;
        };
        quench_runtime::staged::NumericFrame::prove_number(self, stage, register, miss)?;
        calls::number_return(self, stage, register)
    }

    #[inline(always)]
    fn load_local(
        &mut self,
        stage: &mut Emit<'_, '_>,
        slot: u16,
        _miss: Option<ir::Block>,
    ) -> Option<(ir::Value, RegisterFact)> {
        let address = self
            .locals
            .then(|| local_slot_address(stage.builder, self.payload, slot))?;
        let value = stage.raw_load(Lane::I64, regions::frame(), address, 0);
        Some((value, RegisterFact::canonical()))
    }

    #[inline(always)]
    fn store_local(
        &mut self,
        stage: &mut Emit<'_, '_>,
        slot: u16,
        value: ir::Value,
        _miss: Option<ir::Block>,
    ) -> bool {
        let Some(address) = self
            .locals
            .then(|| local_slot_address(stage.builder, self.payload, slot))
        else {
            return false;
        };
        stage.store_word(regions::frame(), value, address, 0);
        true
    }
}
