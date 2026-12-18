//! Preheader invariant shape and dense array hoisting plus `FieldPlan`/`StorePlan` builders.

use super::Emit;
use super::input::{
    FieldReadEntry, FieldReadSnap, FieldStoreSnap, LoopSnapshot, ProtoConst, lookup_sorted,
};
use super::plan::{ArrayHoist, LoopPlan, RegRep};
use quench_edge::{Kind, ShapeId};
use quench_emit::codegen::ir;
use quench_runtime::bytecode::Register;
use quench_runtime::staged::elements::{
    DenseView, guard_zero_origin, prove_view, specialize_wide_view,
};
use quench_runtime::staged::ic::{self, IcOp};
use quench_runtime::staged::property::{
    FieldPlan, PrototypeProof, StoreArm, StoreJoin, StorePlan, receiver,
};
use quench_runtime::staged::value::is_kind;
use quench_runtime::staged::{Form, Stage};
use quench_runtime::typed_ir::Rep;

pub struct HoistedState {
    pub proven_shapes: Vec<(Register, ShapeId)>,
    pub hoisted_records: Vec<(Register, ir::Value)>,
    pub hoisted_views: Vec<(Register, DenseView<ir::Value>, bool)>,
    pub field_ops: Vec<(u16, FieldPlanHolder)>,
    pub store_arms: Vec<(u16, StoreArm)>,
    pub store_watch_clean: bool,
}

pub enum FieldPlanHolder {
    Ops(Vec<IcOp<'static>>),
    Proto {
        shape: ShapeId,
        constants: Vec<(u32, u64)>,
        holder: ShapeId,
    },
    Length,
}

impl FieldPlanHolder {
    pub fn as_plan(&self) -> FieldPlan<'_> {
        match self {
            Self::Ops(ops) => FieldPlan::Ops(ops.as_slice()),
            Self::Proto { shape, constants, holder } => FieldPlan::Inherited {
                shape: *shape,
                constants: constants.as_slice(),
                proof: PrototypeProof::Watched { holder: *holder },
            },
            Self::Length => FieldPlan::Length,
        }
    }
}

pub fn build_plans(snapshot: &LoopSnapshot) -> (Vec<(u16, FieldPlanHolder)>, Vec<(u16, StoreArm)>) {
    (build_field_plans(snapshot), build_store_plans(snapshot))
}

fn build_field_plans(snapshot: &LoopSnapshot) -> Vec<(u16, FieldPlanHolder)> {
    let mut field_ops: Vec<(u16, FieldPlanHolder)> = snapshot
        .field_reads
        .iter()
        .map(|(site, snap)| (*site, build_field_holder(snap, &snapshot.invariant_shapes)))
        .collect();
    field_ops.sort_unstable_by_key(|(site, _)| *site);
    field_ops
}

fn build_field_holder(
    snap: &FieldReadSnap,
    invariant_shapes: &[(Register, ShapeId)],
) -> FieldPlanHolder {
    match snap {
        FieldReadSnap::Own(e) => build_own_plan(e, invariant_shapes),
        FieldReadSnap::Inherited { shape, holder, constants } => {
            let pairs = constants
                .iter()
                .map(|ProtoConst { link, value }| (*link, *value))
                .collect();
            FieldPlanHolder::Proto { shape: *shape, constants: pairs, holder: *holder }
        }
        FieldReadSnap::ArrayLength => FieldPlanHolder::Length,
    }
}

fn build_store_plans(snapshot: &LoopSnapshot) -> Vec<(u16, StoreArm)> {
    let mut store_arms: Vec<(u16, StoreArm)> = snapshot
        .field_stores
        .iter()
        .filter_map(|(site, FieldStoreSnap { shape, slot, slot_ty })| {
            StoreArm::of((*shape, *slot), *slot_ty, *slot_ty).map(|arm| (*site, arm))
        })
        .collect();
    store_arms.sort_unstable_by_key(|(site, _)| *site);
    store_arms
}

fn build_own_plan(
    entry: &FieldReadEntry,
    invariant_shapes: &[(Register, ShapeId)],
) -> FieldPlanHolder {
    let is_invariant = invariant_shapes.iter().any(|(_, s)| *s == entry.shape);
    let form = entry
        .formed
        .map(|raw| ic::form_of_layout(quench_edge::LayoutId::from_raw(raw)))
        .unwrap_or(Form::Either);
    let guard = if !is_invariant && let Some(formed) = entry.formed {
        IcOp::GuardLayout(quench_edge::LayoutId::from_raw(formed))
    } else {
        IcOp::GuardShape(entry.shape)
    };
    FieldPlanHolder::Ops(vec![
        guard,
        IcOp::LoadSlot {
            slot: entry.slot,
            form,
            storage_len: entry.storage_len,
            rep: Rep::Tagged,
        },
    ])
}

/// Hoists invariant receiver shape checks and dense array views into the loop preheader.
pub fn hoist_preheader(
    stage: &mut Emit<'_, '_>,
    snapshot: &LoopSnapshot,
    plan: &LoopPlan,
    vars: &[quench_emit::Variable],
    entry_miss: ir::Block,
) -> HoistedState {
    let mut proven_shapes = Vec::new();
    let mut hoisted_records = Vec::new();
    for &(reg, shape) in &plan.invariant_objects {
        if matches!(plan.rep(reg), RegRep::Tagged) {
            let word = stage.builder.use_var(vars[reg.index()]);
            if let Some(at) = receiver(stage, word, entry_miss)
                && ic::guard_shape(stage, &at, shape, entry_miss).is_some()
            {
                proven_shapes.push((reg, shape));
                hoisted_records.push((reg, at.record));
            }
        }
    }
    let hoisted_views = hoist_array_views(stage, snapshot, plan, vars, entry_miss);
    let (field_ops, store_arms) = build_plans(snapshot);
    let store_watch_clean = if plan.has_stores
        && let Some(payload) = stage.payload
    {
        let clear = stage.counts_clear(payload);
        stage.guard(clear, entry_miss).is_some()
    } else {
        false
    };
    HoistedState {
        proven_shapes,
        hoisted_records,
        hoisted_views,
        field_ops,
        store_arms,
        store_watch_clean,
    }
}

fn hoist_array_views(
    stage: &mut Emit<'_, '_>,
    snapshot: &LoopSnapshot,
    plan: &LoopPlan,
    vars: &[quench_emit::Variable],
    entry_miss: ir::Block,
) -> Vec<(Register, DenseView<ir::Value>, bool)> {
    let mut hoisted_views = Vec::new();
    if !matches!(snapshot.element_views, super::super::ElementViews::Dense)
        || snapshot.crossing == super::Crossing::Bare
    {
        return hoisted_views;
    }
    for hoist in &plan.invariant_arrays {
        if let Some(view) = hoist_one_array_view(stage, plan, vars, hoist, entry_miss) {
            hoisted_views.push((hoist.register, view, hoist.writable));
        }
    }
    hoisted_views
}

fn hoist_one_array_view(
    stage: &mut Emit<'_, '_>,
    plan: &LoopPlan,
    vars: &[quench_emit::Variable],
    hoist: &ArrayHoist,
    entry_miss: ir::Block,
) -> Option<DenseView<ir::Value>> {
    if !matches!(plan.rep(hoist.register), RegRep::Tagged) {
        return None;
    }
    let base = stage.builder.use_var(vars[hoist.register.index()]);
    if hoist.needs_array_kind {
        let is_array = is_kind(stage, base, Kind::DirectArray);
        stage.guard(is_array, entry_miss)?;
    }
    let view = prove_view(stage, base, hoist.writable, entry_miss)?;
    if hoist.wide_expected {
        return specialize_wide_view(stage, view, (hoist.writable, !plan.exact_mode), entry_miss);
    }
    if hoist.needs_array_kind && !plan.exact_mode {
        guard_zero_origin(stage, view, entry_miss)?;
    }
    Some(view)
}

pub fn store_plan(arm: Option<&StoreArm>) -> Option<StorePlan<'_>> {
    let arm = arm?;
    Some(StorePlan::Own {
        arms: std::slice::from_ref(arm),
        join: StoreJoin::Host,
    })
}

pub fn lookup_field_plan(hoisted: &HoistedState, site: u16) -> Option<FieldPlan<'_>> {
    lookup_sorted(&hoisted.field_ops, site).map(FieldPlanHolder::as_plan)
}

pub fn lookup_store_arm(hoisted: &HoistedState, site: u16) -> Option<&StoreArm> {
    lookup_sorted(&hoisted.store_arms, site)
}
