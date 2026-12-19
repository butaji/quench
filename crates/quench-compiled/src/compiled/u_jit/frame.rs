//! `u-jit` staged frame state and SSA representation conversion helpers.

mod arith;
mod traits;

use quench_edge::{Kind, ShapeId};
use quench_emit::Variable;
use quench_emit::codegen::ir;
use quench_emit::codegen::ir::types;
use quench_runtime::bytecode::Register;
use quench_runtime::staged::elements::DenseView;
use quench_runtime::staged::machine::Machine;
use quench_runtime::staged::number_machine::number_truthy;
use quench_runtime::staged::property::Owner;
use quench_runtime::staged::value::{is_kind, tagged_truthiness};
use quench_runtime::staged::{Layout, NumericStage, Stage};
use quench_runtime::wasm::conversion::ScalarConversionOperator;

use crate::compiled::object_slots::Emit;

use super::exit::{ExitEmitter, box_register};
use super::input::LoopSnapshot;
use super::plan::{LoopPlan, RegRep};
use super::property::HoistedState;

/// Control transfer returned by a `u-jit` frame branch or jump step.
#[derive(Clone, Copy)]
pub enum LoopControl {
    Jump,
    Branch(ir::Value),
    Return(ir::Value),
}

/// Which synthetic property plan overrides `field_plan` for the current instruction.
#[derive(Clone, Copy)]
pub enum PlanOverride {
    Marker(usize),
    DirectCall(usize),
}

/// Copyable property-plan view borrowing hoisted preheader tables for `'a`.
#[derive(Clone, Copy)]
pub struct UjitPlans<'a> {
    pub(super) hoisted: &'a HoistedState,
    pub(super) override_plan: Option<PlanOverride>,
}

/// Mutable staged compilation state for one `u-jit` loop region.
pub struct UjitFrame<'a, 'b> {
    pub snapshot: &'a LoopSnapshot,
    pub plan: &'a LoopPlan,
    pub hoisted: &'a HoistedState,
    pub exits: &'b mut ExitEmitter<'a>,
    pub vars: &'a [Variable],
    pub this_word: ir::Value,
    pub root_this_word: ir::Value,
    pub capture_word: Option<ir::Value>,
    pub current_pc: u32,
    pub current_off: usize,
    pub current_miss: ir::Block,
    pub current_element_base: Option<Register>,
    pub current_tagged_exact: bool,
    pub override_plan: Option<PlanOverride>,
    pub block_views: Vec<(Option<Register>, ir::Value, DenseView<ir::Value>, bool)>,
    pub block_typed_views:
        Vec<(Option<Register>, ir::Value, quench_runtime::staged::typed_elements::TypedView<ir::Value>, bool)>,
    pub block_shapes: Vec<(Owner, ShapeId)>,
    pub block_layouts: Vec<(Owner, ShapeId, Layout<ir::Value, ir::Value>)>,
}

impl UjitFrame<'_, '_> {
    pub fn reset_block_caches(&mut self, pc: u32) {
        self.current_pc = pc;
        self.block_views.clear();
        self.block_typed_views.clear();
        self.block_shapes.clear();
        self.block_layouts.clear();
    }

    pub fn lookup_kept_layout(
        &self,
        owner: Owner,
        shape: ShapeId,
    ) -> Option<Layout<ir::Value, ir::Value>> {
        if owner == Owner::This
            && self.this_word == self.root_this_word
            && self.hoisted.hoisted_this_shape == Some(shape)
            && let Some(layout) = self.hoisted.hoisted_this_layout
        {
            return Some(layout);
        }
        if let Owner::Register(reg) = owner
            && let Some(&(_, _, layout)) = self
                .hoisted
                .hoisted_layouts
                .iter()
                .find(|&&(r, s, _)| r == reg && s == shape)
        {
            return Some(layout);
        }
        self.block_layouts
            .iter()
            .find(|(o, s, _)| *o == owner && *s == shape)
            .map(|(_, _, layout)| *layout)
    }

    pub fn record_shape_and_layout(
        &mut self,
        owner: Owner,
        shape: ShapeId,
        layout: Layout<ir::Value, ir::Value>,
    ) {
        if let Some((_, existing)) = self.block_shapes.iter_mut().find(|(o, _)| *o == owner) {
            *existing = shape;
        } else {
            self.block_shapes.push((owner, shape));
        }
        self.block_layouts.push((owner, shape, layout));
    }

    pub fn read_var(&self, stage: &mut Emit<'_, '_>, reg: Register) -> ir::Value {
        stage.builder.use_var(self.vars[reg.index()])
    }

    pub fn write_var(
        &mut self,
        stage: &mut Emit<'_, '_>,
        dest: Register,
        word: ir::Value,
        src_fact: RegRep,
    ) {
        let target = self.plan.rep(dest);
        if let Some(converted) = convert_for_write(stage, word, src_fact, target, self.current_miss)
        {
            stage.builder.def_var(self.vars[dest.index()], converted);
            self.invalidate_reg_caches(dest);
        }
    }

    fn invalidate_reg_caches(&mut self, reg: Register) {
        let owner = Owner::Register(reg);
        self.block_shapes.retain(|&(o, _)| o != owner);
        self.block_layouts.retain(|&(o, _, _)| o != owner);
        self.block_views.retain(|&(r, _, _, _)| r != Some(reg));
        self.block_typed_views.retain(|&(r, _, _, _)| r != Some(reg));
    }
}

/// Unboxes a tagged JS Number or Lua float into an `F64` SSA value, guarding on `miss`.
pub fn emit_unbox_f64(
    stage: &mut Emit<'_, '_>,
    tagged: ir::Value,
    lua_float: bool,
    miss: ir::Block,
) -> Option<ir::Value> {
    let double = is_kind(stage, tagged, Kind::Double);
    if lua_float {
        stage.guard(double, miss)?;
        return Some(stage.f64_from_bits(tagged));
    }
    let int = is_kind(stage, tagged, Kind::Int32);
    let number = stage.any(int, double);
    stage.guard(number, miss)?;
    Some(stage.choose(
        int,
        |s| {
            let low = s.narrow(tagged);
            s.i32_to_f64(low)
        },
        |s| s.f64_from_bits(tagged),
    ))
}

pub fn emit_unbox_bool(
    stage: &mut Emit<'_, '_>,
    tagged: ir::Value,
    miss: ir::Block,
) -> Option<ir::Value> {
    let is_bool = is_kind(stage, tagged, Kind::Boolean);
    stage.guard(is_bool, miss)?;
    Some(stage.eq_imm(tagged, quench_runtime::Value::TRUE.to_bits()))
}

fn convert_from_tagged(
    stage: &mut Emit<'_, '_>,
    tagged: ir::Value,
    target: RegRep,
    miss: ir::Block,
) -> Option<ir::Value> {
    match target {
        RegRep::Tagged => Some(tagged),
        RegRep::Int32 => unbox_int32(stage, tagged, miss),
        RegRep::Bool => emit_unbox_bool(stage, tagged, miss),
        RegRep::Float64 { lua_float } => emit_unbox_f64(stage, tagged, lua_float, miss),
    }
}

pub(super) fn convert_for_write(
    stage: &mut Emit<'_, '_>,
    word: ir::Value,
    src_fact: RegRep,
    target: RegRep,
    miss: ir::Block,
) -> Option<ir::Value> {
    match (src_fact, target) {
        (_, RegRep::Tagged) => Some(box_register(stage, src_fact, word)),
        (RegRep::Tagged, _) => convert_from_tagged(stage, word, target, miss),
        (RegRep::Int32, RegRep::Int32) => Some(to_i32(stage, word)),
        (RegRep::Bool, RegRep::Bool) | (RegRep::Float64 { .. }, RegRep::Float64 { .. }) => {
            Some(word)
        }
        (RegRep::Int32, RegRep::Float64 { .. }) => {
            let narrow = to_i32(stage, word);
            Some(stage.i32_to_f64(narrow))
        }
        (RegRep::Float64 { .. }, RegRep::Int32) => float_to_exact_int32(stage, word, miss),
        _ => {
            let boxed = box_register(stage, src_fact, word);
            convert_from_tagged(stage, boxed, target, miss)
        }
    }
}

fn unbox_int32(stage: &mut Emit<'_, '_>, tagged: ir::Value, miss: ir::Block) -> Option<ir::Value> {
    let int = is_kind(stage, tagged, Kind::Int32);
    stage.guard(int, miss)?;
    Some(stage.narrow(tagged))
}

fn float_to_exact_int32(
    stage: &mut Emit<'_, '_>,
    float_val: ir::Value,
    miss: ir::Block,
) -> Option<ir::Value> {
    let int_val = stage.to_int32(float_val, miss)?;
    let back = stage.i32_to_f64(int_val);
    let exact = stage.float_eq(back, float_val);
    stage.guard(exact, miss)?;
    let bits = stage.convert(ScalarConversionOperator::ReinterpretF64I64, float_val);
    let not_neg_zero = stage.ne_imm(bits, (-0.0_f64).to_bits());
    stage.guard(not_neg_zero, miss)?;
    Some(int_val)
}

pub(super) fn to_i32(stage: &mut Emit<'_, '_>, word: ir::Value) -> ir::Value {
    if stage.builder.func().dfg.value_type(word) == types::I32 {
        word
    } else {
        stage.narrow(word)
    }
}

pub(super) fn truthiness_for_rep(
    stage: &mut Emit<'_, '_>,
    val: ir::Value,
    rep: RegRep,
    miss: ir::Block,
) -> Option<ir::Value> {
    match rep {
        RegRep::Bool => Some(val),
        RegRep::Int32 => {
            let extended = stage.uextend32(val);
            Some(stage.ne_imm(extended, 0_u64))
        }
        RegRep::Float64 { .. } => Some(number_truthy(stage.builder, val)),
        RegRep::Tagged => {
            let (undecided, truthy) = tagged_truthiness(stage, val);
            let decided = stage.not(undecided);
            stage.guard(decided, miss)?;
            Some(truthy)
        }
    }
}

