//! Staged Frame, Global, Call, Property, and Element trait implementations for `UjitFrame`.

use std::mem::offset_of;

use quench_bjit::shared_words::{CAPTURE_ADDRESS_BITS, CAPTURE_STORES_BIT};
use quench_edge::{Kind, ShapeId};
use quench_emit::codegen::ir;
use quench_runtime::Value;
use quench_runtime::bytecode::{FieldLookup, Operand, Register};
use quench_runtime::staged::barrier::{MarkList, counted_store_unlogged, value_unlogged_array};
use quench_runtime::staged::element_rows::ElementView;
use quench_runtime::staged::elements::{DenseView, array_length, prove_view};
use quench_runtime::staged::environment::dense_capture;
use quench_runtime::staged::ic::Reached;
use quench_runtime::staged::layout_offsets::STORE_WATCH_COUNTS;
use quench_runtime::staged::machine::Lane;
use quench_runtime::staged::property::{FieldPlan, Owner, PlanSource, PropertyFrame, StorePlan, receiver};
use quench_runtime::staged::region::Region;
use quench_runtime::staged::value::{is_kind, nullish_or_false_truthy};
use quench_runtime::staged::{
    AllocationFrame, ArithFrame, CallFrame, Constant, ElementFrame, EnvironmentFrame, Frame,
    GlobalBinding, GlobalFrame, HostStepFrame, Layout, NumericFrame, NumericStage, Shaped, Stage,
    TruthRule, emit_stage_rules,
};
use quench_runtime::typed_ir::Type;

use crate::compiled::object_slots::Emit;
use crate::compiled::{EmitProof, JsStepDispatch};

use super::super::exit::box_register;
use super::super::input::{GlobalSnap, lookup_sorted};
use super::super::plan::RegRep;
use super::super::property::{lookup_field_plan, lookup_store_arm, store_plan};
use super::{LoopControl, UjitFrame, UjitPlans, truthiness_for_rep};

const CAPTURE_PTR_MASK: u64 = ((1_u64 << CAPTURE_ADDRESS_BITS) - 1) & !(CAPTURE_STORES_BIT as u64);

impl PlanSource for UjitPlans<'_> {
    type Read<'a>
        = FieldPlan<'a>
    where
        Self: 'a;

    fn field_plan(&self, lookup: FieldLookup) -> Option<Self::Read<'_>> {
        if let Some(override_plan) = self.override_plan {
            let (table, off) = match override_plan {
                super::PlanOverride::Marker(off) => (&self.hoisted.marker_plans, off),
                super::PlanOverride::DirectCall(off) => (&self.hoisted.direct_call_plans, off),
            };
            return lookup_sorted(table, off)
                .map(super::super::property::FieldPlanHolder::as_plan);
        }
        let FieldLookup::Atom { cache_site, .. } = lookup else {
            return None;
        };
        lookup_field_plan(self.hoisted, cache_site)
    }

    fn store_plan(&self, site: u16) -> Option<StorePlan<'_>> {
        store_plan(lookup_store_arm(self.hoisted, site))
    }
}

impl Frame<Emit<'_, '_>> for UjitFrame<'_, '_> {
    type Fact = RegRep;
    type Control = LoopControl;

    fn fact(&self, register: Register) -> RegRep {
        self.plan.rep(register)
    }

    fn register_type(&self, register: Register) -> Option<Type> {
        match self.plan.rep(register) {
            RegRep::Int32 => Some(Type::INT32),
            RegRep::Bool => Some(super::super::plan::BOOL_TYPE),
            RegRep::Float64 { .. } => Some(Type::NUMBER),
            RegRep::Tagged => Some(Type::ANY),
        }
    }

    fn read(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> ir::Value {
        self.read_var(stage, register)
    }

    fn tagged(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> ir::Value {
        let word = self.read_var(stage, register);
        box_register(stage, self.plan.rep(register), word)
    }

    fn write(&mut self, stage: &mut Emit<'_, '_>, register: Register, value: ir::Value, fact: RegRep) {
        self.write_var(stage, register, value, fact);
    }

    fn this(&mut self, _stage: &mut Emit<'_, '_>) -> ir::Value {
        self.this_word
    }

    fn define_this(&mut self, stage: &mut Emit<'_, '_>, destination: Register, this: ir::Value) {
        self.write_var(stage, destination, this, RegRep::Tagged);
    }

    fn constant(&mut self, stage: &mut Emit<'_, '_>, constant: Constant) -> (ir::Value, RegRep) {
        let value = constant.value;
        if let Some(int_val) = value.as_int() {
            (stage.i32_constant(int_val), RegRep::Int32)
        } else if let Some(b) = value.as_bool() {
            (emit_stage_rules::constant(stage.builder, Lane::I8, i64::from(b)), RegRep::Bool)
        } else if let Some(num_val) = value.as_number() {
            (
                stage.f64_constant(num_val),
                RegRep::Float64 { lua_float: self.plan.exact_mode },
            )
        } else {
            (stage.constant(value.to_bits()), RegRep::Tagged)
        }
    }

    fn truthiness(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> Option<ir::Value> {
        let val = self.read_var(stage, register);
        truthiness_for_rep(stage, val, self.plan.rep(register), self.current_miss)
    }

    fn truthiness_under(
        &mut self,
        stage: &mut Emit<'_, '_>,
        register: Register,
        rule: TruthRule,
    ) -> Option<ir::Value> {
        if rule == TruthRule::Coercive {
            return self.truthiness(stage, register);
        }
        match self.plan.rep(register) {
            RegRep::Bool => Some(self.read_var(stage, register)),
            RegRep::Int32 | RegRep::Float64 { .. } => {
                Some(emit_stage_rules::constant(stage.builder, Lane::I8, 1))
            }
            RegRep::Tagged => {
                let bits = self.tagged(stage, register);
                Some(nullish_or_false_truthy(stage, bits))
            }
        }
    }

    fn branch(&mut self, _stage: &mut Emit<'_, '_>, condition: ir::Value) -> LoopControl {
        LoopControl::Branch(condition)
    }

    fn jump(&mut self, _stage: &mut Emit<'_, '_>) -> LoopControl {
        LoopControl::Jump
    }

    fn boolean(&mut self, _stage: &mut Emit<'_, '_>, condition: ir::Value) -> (ir::Value, RegRep) {
        (condition, RegRep::Bool)
    }

    fn capture_slot(
        &mut self,
        stage: &mut Emit<'_, '_>,
        depth: u16,
        slot: u16,
        root: bool,
    ) -> Option<(ir::Value, RegRep)> {
        if depth != 0 || root {
            return None;
        }
        let cap_word = self.capture_word?;
        let values = stage.and_imm(cap_word, CAPTURE_PTR_MASK);
        let len = stage.shr_imm(cap_word, u64::from(CAPTURE_ADDRESS_BITS));
        let val = dense_capture(stage, values, len, slot, self.current_miss)?;
        Some((val, RegRep::Tagged))
    }

    fn ret(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> Option<LoopControl> {
        Some(LoopControl::Return(self.tagged(stage, register)))
    }
}

impl GlobalFrame<Emit<'_, '_>> for UjitFrame<'_, '_> {
    fn global_binding(&mut self, _proof: &EmitProof) -> GlobalBinding {
        match lookup_sorted(&self.snapshot.globals, self.current_pc) {
            Some(&GlobalSnap::Constant(value)) => GlobalBinding::Constant(value),
            Some(&GlobalSnap::Held { value, ty }) => GlobalBinding::Held { value, ty },
            None => GlobalBinding::Dynamic,
        }
    }

    fn global_constant(
        &mut self,
        stage: &mut Emit<'_, '_>,
        destination: Register,
        value: Value,
    ) -> Option<()> {
        let (word, rep) = Frame::constant(self, stage, Constant::untyped(value));
        self.write_var(stage, destination, word, rep);
        Some(())
    }

    fn global_held(
        &mut self,
        stage: &mut Emit<'_, '_>,
        destination: Register,
        value: Value,
        _ty: Type,
    ) -> Option<()> {
        let (word, rep) = Frame::constant(self, stage, Constant::untyped(value));
        self.write_var(stage, destination, word, rep);
        Some(())
    }
}

impl EnvironmentFrame<Emit<'_, '_>> for UjitFrame<'_, '_> {
    fn environment(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _slot: u16,
    ) -> Option<(ir::Value, RegRep)> {
        let payload = stage.payload?;
        let off = offset_of!(JsStepDispatch, head.environment_storage) as i32;
        let storage = stage.load_u64(Region::Dispatch.readonly(), payload, off);
        Some((storage, RegRep::Tagged))
    }
}
impl HostStepFrame<Emit<'_, '_>> for UjitFrame<'_, '_> {}
impl AllocationFrame<Emit<'_, '_>> for UjitFrame<'_, '_> {}
impl CallFrame<Emit<'_, '_>> for UjitFrame<'_, '_> {}
impl NumericFrame<Emit<'_, '_>> for UjitFrame<'_, '_> {}

impl<'a> PropertyFrame<Emit<'_, '_>> for UjitFrame<'a, '_> {
    type Plans = UjitPlans<'a>;

    fn plans(&self) -> UjitPlans<'a> {
        UjitPlans {
            hoisted: self.hoisted,
            override_plan: self.override_plan,
        }
    }

    fn value_fact(&self, register: Register) -> Type {
        match self.plan.rep(register) {
            RegRep::Int32 => Type::INT32,
            RegRep::Bool => super::super::plan::BOOL_TYPE,
            RegRep::Float64 { .. } => Type::NUMBER,
            RegRep::Tagged => Type::ANY,
        }
    }

    fn receiver_record(
        &mut self,
        stage: &mut Emit<'_, '_>,
        owner: Owner,
        object: ir::Value,
        _readable: bool,
        miss: ir::Block,
    ) -> Option<Reached<ir::Value, ir::Value>> {
        if owner == Owner::This
            && self.this_word == self.root_this_word
            && let Some(record) = self.hoisted.hoisted_this_record
        {
            return Some(Reached::bare(record));
        }
        if let Owner::Register(reg) = owner
            && let Some((_, record)) = self.hoisted.hoisted_records.iter().find(|&&(r, _)| r == reg)
        {
            return Some(Reached::bare(*record));
        }
        receiver(stage, object, miss)
    }

    fn proven_shape(&mut self, _stage: &mut Emit<'_, '_>, owner: Owner) -> Option<ShapeId> {
        if owner == Owner::This
            && self.this_word == self.root_this_word
            && let Some(shape) = self.hoisted.hoisted_this_shape
        {
            return Some(shape);
        }
        if let Owner::Register(reg) = owner
            && let Some(&(_, shape)) = self.hoisted.proven_shapes.iter().find(|&&(r, _)| r == reg)
        {
            return Some(shape);
        }
        self.block_shapes.iter().find(|(o, _)| *o == owner).map(|(_, s)| *s)
    }

    fn prove_shape(
        &mut self,
        _stage: &mut Emit<'_, '_>,
        owner: Owner,
        (shape, _): (ShapeId, Shaped<ir::Value>),
        _direct: bool,
    ) {
        if let Some((_, existing)) = self.block_shapes.iter_mut().find(|(o, _)| *o == owner) {
            *existing = shape;
        } else {
            self.block_shapes.push((owner, shape));
        }
    }

    fn kept_layout(&self, owner: Owner, shape: ShapeId) -> Option<Layout<ir::Value, ir::Value>> {
        self.lookup_kept_layout(owner, shape)
    }

    fn keep_layout(
        &mut self,
        owner: Owner,
        (shape, _): (ShapeId, Shaped<ir::Value>),
        layout: Layout<ir::Value, ir::Value>,
    ) {
        self.block_layouts.push((owner, shape, layout));
    }

    fn hold_prototype(
        &mut self,
        _stage: &mut Emit<'_, '_>,
        _shape: ShapeId,
        _miss: ir::Block,
    ) -> Option<()> {
        Some(())
    }

    fn length_read(
        &mut self,
        stage: &mut Emit<'_, '_>,
        object: ir::Value,
        miss: ir::Block,
    ) -> Option<ir::Value> {
        array_length(stage, object, miss)
    }
}

impl ElementFrame<Emit<'_, '_>> for UjitFrame<'_, '_> {
    fn array_records(&mut self, stage: &mut Emit<'_, '_>) -> Option<()> {
        stage.payload.is_some().then_some(())
    }

    fn key_word(&mut self, stage: &mut Emit<'_, '_>, key: Operand) -> Option<ir::Value> {
        if let Some(reg) = key.register_index() {
            return Some(self.tagged(stage, reg));
        }
        let val = self.constant_operand(key)?;
        Some(stage.constant(val.to_bits()))
    }

    fn index_key(
        &mut self,
        stage: &mut Emit<'_, '_>,
        key: Operand,
        miss: ir::Block,
    ) -> Option<ir::Value> {
        if let Some(idx) = int_key_uextend(self, stage, key) {
            return Some(idx);
        }
        let bits = self.key_word(stage, key)?;
        let int = is_kind(stage, bits, Kind::Int32);
        stage.guard(int, miss)?;
        Some(stage.and_imm(bits, u64::from(u32::MAX)))
    }

    fn index_offset(
        &mut self,
        stage: &mut Emit<'_, '_>,
        key: Operand,
        miss: ir::Block,
    ) -> Option<ir::Value> {
        if let Some(reg) = key.register_index()
            && self.plan.rep(reg) == RegRep::Int32
        {
            let val = self.read_var(stage, reg);
            if !self.snapshot.non_negative_index.contains(self.current_off) {
                let neg = stage.i32_is_negative(val);
                stage.guard_false(neg, miss)?;
            }
            return Some(stage.uextend32(val));
        }
        if let Some(int_val) = key_const_int(self, key) {
            return (int_val >= 0).then(|| stage.constant(u64::from(int_val as u32)));
        }
        let bits = self.key_word(stage, key)?;
        let int = is_kind(stage, bits, Kind::Int32);
        stage.guard(int, miss)?;
        let val = stage.narrow(bits);
        let neg = stage.i32_is_negative(val);
        stage.guard_false(neg, miss)?;
        Some(stage.uextend32(val))
    }

    fn typed_values(&self) -> bool {
        true
    }

    fn wrapping_element(&mut self, stage: &mut Emit<'_, '_>, operand: Operand) -> Option<ir::Value> {
        if let Some(reg) = operand.register_index()
            && self.plan.rep(reg) == RegRep::Int32
        {
            return Some(self.read_var(stage, reg));
        }
        self.held_int(stage, operand).map(quench_runtime::staged::Int32::word)
    }

    fn kept_view(
        &mut self,
        stage: &mut Emit<'_, '_>,
        base: ir::Value,
        writable: bool,
    ) -> Option<ElementView<ir::Value>> {
        if let Some(kind) = self.snapshot.typed_rows.get(self.current_off).copied().flatten() {
            return self.typed_view_for(stage, base, kind, writable).map(ElementView::Typed);
        }
        if let Some(reg) = self.current_element_base
            && let Some(&(_, mut view, is_w)) = self
                .hoisted
                .hoisted_views
                .iter()
                .find(|&&(r, _, _)| r == reg)
            && (!writable || is_w)
        {
            if !self.plan.exact_mode && self.snapshot.within_bounds.contains(self.current_off) {
                view.within = true;
            }
            return Some(ElementView::Dense(view));
        }
        self.block_views
            .iter()
            .find(|&&(reg, v_base, _, is_w)| {
                let same_reg = reg.is_some() && reg == self.current_element_base;
                (same_reg || v_base == base) && (!writable || is_w)
            })
            .map(|&(_, _, view, _)| ElementView::Dense(view))
    }

    fn keep_view(
        &mut self,
        _stage: &mut Emit<'_, '_>,
        base: ir::Value,
        writable: bool,
        view: DenseView<ir::Value>,
    ) {
        self.block_views
            .push((self.current_element_base, base, view, writable));
    }

    fn array_store_gate(
        &mut self,
        stage: &mut Emit<'_, '_>,
        base: ir::Value,
        value: ir::Value,
        miss: ir::Block,
    ) -> Option<()> {
        let payload = stage.payload?;
        let list = MarkList {
            blocks: offset_of!(JsStepDispatch, head.array_mark_blocks),
            count: offset_of!(JsStepDispatch, head.array_mark_block_count),
        };
        if self.hoisted.store_watch_clean {
            return value_unlogged_array(stage, payload, list, base, value, miss);
        }
        let watch = offset_of!(JsStepDispatch, head.store_watch);
        counted_store_unlogged(stage, payload, (watch, STORE_WATCH_COUNTS), list, base, value, miss)
    }

    fn proved_view(
        &mut self,
        stage: &mut Emit<'_, '_>,
        object: ir::Value,
        writable: bool,
    ) -> Option<DenseView<ir::Value>> {
        if let Some(ElementView::Dense(view)) = self.kept_view(stage, object, writable) {
            return Some(view);
        }
        self.array_records(stage)?;
        let view = prove_view(stage, object, writable, self.current_miss)?;
        self.keep_view(stage, object, writable, view);
        Some(view)
    }
}

fn int_key_uextend(
    frame: &UjitFrame<'_, '_>,
    stage: &mut Emit<'_, '_>,
    key: Operand,
) -> Option<ir::Value> {
    if let Some(reg) = key.register_index()
        && frame.plan.rep(reg) == RegRep::Int32
    {
        let val = frame.read_var(stage, reg);
        return Some(stage.uextend32(val));
    }
    key_const_int(frame, key).map(|n| stage.constant(u64::from(n as u32)))
}

fn key_const_int(frame: &UjitFrame<'_, '_>, key: Operand) -> Option<i32> {
    let idx = key.constant_index()?;
    frame.snapshot.constant_value(usize::from(idx))?.as_int()
}

impl UjitFrame<'_, '_> {
    fn typed_view_for(
        &mut self,
        stage: &mut Emit<'_, '_>,
        base: ir::Value,
        kind: quench_runtime::tier_surface::TypedArrayKind,
        writable: bool,
    ) -> Option<quench_runtime::staged::typed_elements::TypedView<ir::Value>> {
        use quench_runtime::staged::typed_elements::NativeKind;
        use quench_runtime::staged::typed_view::{TypedRecords, ViewAccess, prove_typed_view};
        if let Some(reg) = self.current_element_base
            && let Some(&(_, view, is_w)) = self
                .hoisted
                .hoisted_typed_views
                .iter()
                .find(|&&(r, _, _)| r == reg)
            && (!writable || is_w)
        {
            return Some(view);
        }
        if let Some(&(_, _, view, _)) = self.block_typed_views.iter().find(|&&(reg, v_base, _, is_w)| {
            let same_reg = reg.is_some() && reg == self.current_element_base;
            (same_reg || v_base == base) && (!writable || is_w)
        }) {
            return Some(view);
        }
        let payload = stage.payload?;
        let records = TypedRecords {
            directory: stage.load_u64(
                Region::Dispatch.readonly(),
                payload,
                offset_of!(JsStepDispatch, head.typed_view_directory) as i32,
            ),
            pages: stage.load_u64(
                Region::Dispatch.readonly(),
                payload,
                offset_of!(JsStepDispatch, head.typed_view_pages) as i32,
            ),
            relocations: stage.load_u64(
                Region::Dispatch.readonly(),
                payload,
                offset_of!(JsStepDispatch, head.buffer_relocations) as i32,
            ),
        };
        let native = NativeKind::new(kind)?;
        let access = ViewAccess { kind: Some(native), writable };
        let view = prove_typed_view(stage, records, base, access, self.current_miss)?;
        self.block_typed_views
            .push((self.current_element_base, base, view, writable));
        Some(view)
    }
}
