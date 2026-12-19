//! Bottom-up recursive inline call planning and callee eligibility checks for `u-jit`.

use std::rc::Rc;

use quench_runtime::bytecode::unfold::renamed;
use quench_runtime::bytecode::{
    FieldBase, FieldLayout, Function, InstructionField, Register, ResidualProgram, WideInstruction,
};
use quench_runtime::staged::forms::{Callee, Invocation, Receiver};
use quench_runtime::staged::{CallOperation, DecodeContext, Operation};
use quench_runtime::value::Value;
use quench_runtime::vm::Vm;
use quench_runtime::vm::engine_types::LaneView;

use crate::compiled::NativeFieldLoad;
use crate::compiled::lane_interface::site_targets_in_lane;
use crate::compiled::object_slots::{InheritedConstantOps1, NativeFieldLoadOps1};

use super::super::input::{FieldReadEntry, decode_value_constant};
use super::{GuardKind, MAX_CALLEE_INSNS, MAX_INLINE_DEPTH, MAX_UNIT_INSNS, MAX_UNIT_REGS};

#[derive(Clone)]
pub(super) struct ResolvedTarget {
    pub function_id: u32,
    pub callee_val: Value,
    pub guard: GuardKind,
    pub load: Option<Rc<NativeFieldLoad>>,
    pub holder: Option<u32>,
    pub chains: Vec<quench_runtime::code_dependencies::PrototypeChain>,
}

pub(super) struct PlannedCall {
    pub target: ResolvedTarget,
    pub callee_code: Vec<WideInstruction>,
    pub child_plan: Vec<Option<PlannedCall>>,
    pub expanded_len: usize,
}

pub(super) struct PlanCtx<'a> {
    pub vm: &'a Vm,
    pub program: &'a ResidualProgram,
    pub constants: &'a [Value],
}

pub(super) struct Budget {
    pub insns_left: usize,
    pub regs_used: u16,
    pub active_fns: Vec<u32>,
}

impl<'a> PlanCtx<'a> {
    pub fn plan_root(&self, root_fn: u32, root_code: &[WideInstruction], root_regs: u16) -> Vec<Option<PlannedCall>> {
        let mut budget = Budget {
            insns_left: MAX_UNIT_INSNS.saturating_sub(root_code.len()),
            regs_used: root_regs,
            active_fns: vec![root_fn],
        };
        self.plan_calls(root_fn, root_code, 0, &mut budget)
    }

    fn plan_calls(
        &self,
        function_id: u32,
        code: &[WideInstruction],
        depth: usize,
        budget: &mut Budget,
    ) -> Vec<Option<PlannedCall>> {
        if depth >= MAX_INLINE_DEPTH {
            return (0..code.len()).map(|_| None).collect();
        }
        code.iter()
            .enumerate()
            .map(|(pc, &insn)| self.plan_one_call(function_id, pc as u32, insn, depth, budget))
            .collect()
    }

    fn plan_one_call(
        &self,
        function_id: u32,
        pc: u32,
        insn: WideInstruction,
        depth: usize,
        budget: &mut Budget,
    ) -> Option<PlannedCall> {
        let site = self.decode_call(insn)?;
        if !supported_site(site) {
            return None;
        }
        let target = match site.callee {
            Callee::Register(_) => self.resolve_register_call(function_id, pc)?,
            Callee::Method { site: ms_idx, .. } => self.resolve_method_call(function_id, pc, ms_idx)?,
            Callee::Known(_) => return None,
        };
        self.try_expand_callee(target, site.receiver, depth, budget)
    }

    fn try_expand_callee(
        &self,
        target: ResolvedTarget,
        receiver: Receiver,
        depth: usize,
        budget: &mut Budget,
    ) -> Option<PlannedCall> {
        if budget.active_fns.contains(&target.function_id) {
            return None;
        }
        let callee = self.program.function_get(target.function_id as usize)?;
        let code: Vec<WideInstruction> = callee.instructions().collect();
        let next_regs = budget.regs_used.checked_add(callee.registers)?;
        if !callee_header_ok(callee, next_regs) || !callee_body_ok(callee, &code, receiver) {
            return None;
        }
        let base_cost = code.iter().map(|&r| non_call_len(r)).sum::<usize>();
        if base_cost > budget.insns_left {
            return None;
        }
        let saved_insns = budget.insns_left;
        let saved_regs = budget.regs_used;
        budget.insns_left -= base_cost;
        budget.regs_used = next_regs;
        budget.active_fns.push(target.function_id);
        let child_plan = self.plan_calls(target.function_id, &code, depth + 1, budget);
        budget.active_fns.pop();
        if !child_renames_ok(&code, &child_plan, callee.registers, saved_regs) {
            budget.insns_left = saved_insns;
            budget.regs_used = saved_regs;
            return None;
        }
        let expanded_len = 1 + expanded_slice_len(&code, &child_plan, true);
        Some(PlannedCall {
            target,
            callee_code: code,
            child_plan,
            expanded_len,
        })
    }

    pub fn decode_call(&self, insn: WideInstruction) -> Option<Invocation> {
        let constant_at = |idx: usize| decode_value_constant(self.constants, idx);
        let decode_ctx = DecodeContext {
            constants: &[],
            constant_at: Some(&constant_at),
            method_sites: DecodeContext::of(self.program).method_sites,
        };
        match Operation::<u64, ()>::decode_projected(insn, decode_ctx, (|| (), ()), false)? {
            Operation::Call(CallOperation::Site(site)) => Some(site),
            _ => None,
        }
    }

    fn resolve_register_call(&self, function_id: u32, pc: u32) -> Option<ResolvedTarget> {
        let (fn_id, callee_val) = self.unique_site_callee(function_id, pc)?;
        Some(ResolvedTarget {
            function_id: fn_id,
            callee_val,
            guard: GuardKind::Identity {
                callee_reg: Register::from_raw(0),
                expected_callee: callee_val.to_bits(),
            },
            load: None,
            holder: None,
            chains: Vec::new(),
        })
    }

    fn resolve_method_call(
        &self,
        function_id: u32,
        pc: u32,
        ms_idx: u32,
    ) -> Option<ResolvedTarget> {
        let ms = DecodeContext::of(self.program).method_sites.get(ms_idx as usize)?;
        let loads = self.vm.native_field_read_descriptors(ms.cache_site);
        let [load] = loads.as_slice() else {
            return None;
        };
        if load.function_shape || load.guessed() || load.absent {
            return None;
        }
        let shape = load.shape()?;
        let load_rc = Rc::new(load.clone());
        if let Some(holder) = load.holder {
            return self.method_inherited_target(load, load_rc, shape, holder);
        }
        let (fn_id, callee_val) = self.unique_site_callee(function_id, pc)?;
        Some(ResolvedTarget {
            function_id: fn_id,
            callee_val,
            guard: GuardKind::MethodOwn {
                entry: FieldReadEntry {
                    shape,
                    slot: load.slot,
                    storage_len: load.storage_len,
                    formed: load.formed,
                    ty: load.ty,
                },
                expected_callee: callee_val.to_bits(),
            },
            load: Some(load_rc),
            holder: None,
            chains: Vec::new(),
        })
    }

    fn method_inherited_target(
        &self,
        load: &NativeFieldLoad,
        load_rc: Rc<NativeFieldLoad>,
        shape: quench_edge::ShapeId,
        holder: u32,
    ) -> Option<ResolvedTarget> {
        let inherited = load.inherited?;
        let &[(link, callee_val)] = inherited.values() else {
            return None;
        };
        let (_, fn_id, _) = self.vm.same_realm_user_target(callee_val)?;
        Some(ResolvedTarget {
            function_id: fn_id,
            callee_val,
            guard: GuardKind::MethodInherited {
                shape,
                holder: quench_edge::ShapeId::from_raw(holder),
                link,
                expected_callee: callee_val.to_bits(),
            },
            load: Some(load_rc),
            holder: Some(holder),
            chains: inherited.chains().collect(),
        })
    }

    fn unique_site_callee(&self, function_id: u32, pc: u32) -> Option<(u32, Value)> {
        let view = view_of_function(self.vm, function_id)?;
        let targets = site_targets_in_lane(self.vm, view, pc);
        let [target] = targets.as_slice() else {
            return None;
        };
        let callee_val = target.identity()?;
        let (_, fn_id, _) = self.vm.same_realm_user_target(callee_val)?;
        (fn_id == target.function).then_some((fn_id, callee_val))
    }
}

pub(super) fn view_of_function(vm: &Vm, function_id: u32) -> Option<&LaneView> {
    let views = vm.programs.views_in_lane(vm.active.program)?;
    let entry = views.get(function_id as usize)?;
    quench_runtime::vm::program_store::derived_lane_view(entry)
}

pub(super) fn non_call_len(raw: WideInstruction) -> usize {
    if !raw.op().is_return() && raw.split_return().1 {
        2
    } else {
        1
    }
}

pub(super) fn expanded_slice_len(
    code: &[WideInstruction],
    plan: &[Option<PlannedCall>],
    is_callee: bool,
) -> usize {
    code.iter()
        .zip(plan)
        .map(|(&raw, slot)| match slot {
            Some(c) => c.expanded_len,
            None if is_callee => non_call_len(raw),
            None => 1,
        })
        .sum()
}

pub(super) fn rename_preserving_this(
    raw: WideInstruction,
    rename: &dyn Fn(Register) -> Register,
    target: &dyn Fn(u32) -> Option<u32>,
) -> Option<WideInstruction> {
    let b_is_this = raw.op().field_layout(InstructionField::B) == FieldLayout::FieldBase
        && FieldBase(raw.b()) == FieldBase::THIS;
    let out = renamed(raw, rename, Register::from_raw(0), target)?;
    if b_is_this {
        Some(WideInstruction::new(out.op(), out.a(), FieldBase::THIS.0, out.c(), out.imm()))
    } else {
        Some(out)
    }
}

fn supported_site(site: Invocation) -> bool {
    !site.forwards
        && matches!(
            site.receiver,
            Receiver::Register(_) | Receiver::This { path: None } | Receiver::Undefined
        )
}

fn callee_header_ok(callee: &Function, next_regs: u16) -> bool {
    callee.handlers.is_empty()
        && !callee.kind.is_async()
        && !callee.kind.is_generator()
        && !callee.code.is_empty()
        && callee.code.len() <= MAX_CALLEE_INSNS
        && next_regs <= MAX_UNIT_REGS
}

fn callee_body_ok(callee: &Function, code: &[WideInstruction], receiver: Receiver) -> bool {
    let mut uses_this = false;
    for &insn in code {
        match Operation::<u64, ()>::of(insn) {
            Some(
                Operation::LoadCapture { .. }
                | Operation::StoreCapture { .. }
                | Operation::LoadEnvLocal { .. }
                | Operation::StoreEnvLocal { .. }
                | Operation::ArgumentsLength { .. }
                | Operation::ArgumentGet { .. }
                | Operation::CloneEnv { .. },
            ) => return false,
            Some(Operation::LoadThis { .. }) => uses_this = true,
            Some(Operation::GetField { base, .. }) if base == FieldBase::THIS => uses_this = true,
            Some(Operation::SetField { base: None, .. }) => uses_this = true,
            _ => {}
        }
    }
    if callee.kind.is_arrow() && uses_this {
        return false;
    }
    !(matches!(receiver, Receiver::Undefined) && !callee.strict && uses_this)
}

fn child_renames_ok(
    code: &[WideInstruction],
    plan: &[Option<PlannedCall>],
    _callee_regs: u16,
    base_raw: u16,
) -> bool {
    let base = Register::from_raw(base_raw);
    let rename = |r: Register| base.offset(r.raw());
    let keep_jump = |pc: u32| Some(pc);
    code.iter().zip(plan).all(|(&raw, slot)| {
        if slot.is_some() {
            return true;
        }
        let check = if raw.op().is_return() { raw } else { raw.split_return().0 };
        rename_preserving_this(check, &rename, &keep_jump).is_some()
    })
}
