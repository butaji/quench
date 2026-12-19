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

use quench_runtime::staged::Layout;
use quench_runtime::staged::typed_elements::TypedView;

pub struct HoistedState {
    pub proven_shapes: Vec<(Register, ShapeId)>,
    pub hoisted_records: Vec<(Register, ir::Value)>,
    pub hoisted_this_shape: Option<ShapeId>,
    pub hoisted_this_record: Option<ir::Value>,
    pub hoisted_this_layout: Option<Layout<ir::Value, ir::Value>>,
    pub hoisted_layouts: Vec<(Register, ShapeId, Layout<ir::Value, ir::Value>)>,
    pub hoisted_views: Vec<(Register, DenseView<ir::Value>, bool)>,
    pub hoisted_typed_views: Vec<(Register, TypedView<ir::Value>, bool)>,
    pub field_ops: Vec<(u16, FieldPlanHolder)>,
    pub marker_plans: Vec<(usize, FieldPlanHolder)>,
    pub direct_call_plans: Vec<(usize, FieldPlanHolder)>,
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
        .map(|(site, snap)| (*site, build_field_holder(snap)))
        .collect();
    field_ops.sort_unstable_by_key(|(site, _)| *site);
    field_ops
}

fn build_field_holder(snap: &FieldReadSnap) -> FieldPlanHolder {
    match snap {
        FieldReadSnap::Own(e) => build_own_plan(e),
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

fn build_own_plan(entry: &FieldReadEntry) -> FieldPlanHolder {
    FieldPlanHolder::Ops(vec![
        IcOp::GuardShape(entry.shape),
        IcOp::LoadSlot {
            slot: entry.slot,
            form: Form::Either,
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
    this_word: ir::Value,
    entry_miss: ir::Block,
) -> HoistedState {
    let mut proven_shapes = Vec::new();
    let mut hoisted_records = Vec::new();
    let mut hoisted_layouts = Vec::new();
    for &(reg, shape) in &plan.invariant_objects {
        if matches!(plan.rep(reg), RegRep::Tagged) {
            let word = stage.builder.use_var(vars[reg.index()]);
            if let Some(at) = receiver(stage, word, entry_miss)
                && ic::guard_shape(stage, &at, shape, entry_miss).is_some()
            {
                proven_shapes.push((reg, shape));
                hoisted_records.push((reg, at.record));
                let (formed, len) = super::fast_ops::unique_formed_for_shape(&snapshot.field_reads, shape);
                if len > 0
                    && let Some(layout) = super::fast_ops::hoist_record_layout(stage, at.record, formed, len, entry_miss)
                {
                    hoisted_layouts.push((reg, shape, layout));
                }
            }
        }
    }
    let (hoisted_this_shape, hoisted_this_record, hoisted_this_layout) = match snapshot.this_shape {
        Some(shape) => match receiver(stage, this_word, entry_miss) {
            Some(at) if ic::guard_shape(stage, &at, shape, entry_miss).is_some() => {
                let (formed, len) =
                    super::fast_ops::unique_formed_for_shape(&snapshot.field_reads, shape);
                let layout = (len > 0)
                    .then(|| {
                        super::fast_ops::hoist_record_layout(stage, at.record, formed, len, entry_miss)
                    })
                    .flatten();
                (Some(shape), Some(at.record), layout)
            }
            _ => (None, None, None),
        },
        None => (None, None, None),
    };
    let hoisted_views = hoist_array_views(stage, snapshot, plan, vars, entry_miss);
    let hoisted_typed_views = Vec::new();
    let (field_ops, store_arms) = build_plans(snapshot);
    let store_watch_clean = if plan.has_stores
        && let Some(payload) = stage.payload
    {
        let clear = stage.counts_clear(payload);
        stage.guard(clear, entry_miss).is_some()
    } else {
        false
    };
    let marker_plans = build_marker_plans(snapshot);
    let direct_call_plans = build_direct_call_plans(snapshot);
    HoistedState {
        proven_shapes,
        hoisted_records,
        hoisted_this_shape,
        hoisted_this_record,
        hoisted_this_layout,
        hoisted_layouts,
        hoisted_views,
        hoisted_typed_views,
        field_ops,
        marker_plans,
        direct_call_plans,
        store_arms,
        store_watch_clean,
    }
}

fn build_marker_plans(snapshot: &LoopSnapshot) -> Vec<(usize, FieldPlanHolder)> {
    let Some(inline) = &snapshot.inline else {
        return Vec::new();
    };
    inline
        .markers
        .iter()
        .filter_map(|(off, guard)| {
            let holder = match &guard.guard {
                super::inline::GuardKind::Identity { .. } => return None,
                super::inline::GuardKind::MethodInherited {
                    shape,
                    holder,
                    link,
                    expected_callee,
                } => FieldPlanHolder::Proto {
                    shape: *shape,
                    constants: vec![(*link, *expected_callee)],
                    holder: *holder,
                },
                super::inline::GuardKind::MethodOwn { entry, .. } => build_own_plan(entry),
            };
            Some((*off, holder))
        })
        .collect()
}

fn build_direct_call_plans(snapshot: &LoopSnapshot) -> Vec<(usize, FieldPlanHolder)> {
    snapshot
        .direct_calls
        .iter()
        .filter_map(|(off, site)| {
            let holder = match &site.guard {
                super::calls::DirectCallGuard::MethodInherited {
                    shape,
                    holder,
                    link,
                    expected_callee,
                    ..
                } => FieldPlanHolder::Proto {
                    shape: *shape,
                    constants: vec![(*link, *expected_callee)],
                    holder: *holder,
                },
                super::calls::DirectCallGuard::MethodOwn { entry, .. } => build_own_plan(entry),
                super::calls::DirectCallGuard::Known
                | super::calls::DirectCallGuard::Identity { .. } => return None,
            };
            Some((*off, holder))
        })
        .collect()
}

fn hoist_array_views(
    stage: &mut Emit<'_, '_>,
    snapshot: &LoopSnapshot,
    plan: &LoopPlan,
    vars: &[quench_emit::Variable],
    entry_miss: ir::Block,
) -> Vec<(Register, DenseView<ir::Value>, bool)> {
    let mut hoisted_views = Vec::new();
    let has_cross_call = snapshot
        .direct_calls
        .iter()
        .any(|(_, c)| !matches!(c.target, super::calls::DirectCallTarget::SelfRecursive { .. }));
    if !matches!(snapshot.element_views, super::super::ElementViews::Dense)
        || snapshot.crossing == super::Crossing::Bare
        || has_cross_call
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
