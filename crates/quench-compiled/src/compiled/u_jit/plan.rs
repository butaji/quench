//! SSA register representation inference, reachability, and invariant identification for `u-jit`.

mod transfer;

use self::transfer::transfer_op;
use super::input::LoopSnapshot;
use quench_edge::ShapeId;
use quench_emit::codegen::ir;
use quench_emit::codegen::ir::types;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{Operand, Register, for_each_instruction_successor};
use quench_runtime::staged::{ArithmeticMode, DecodeContext, NumberOperation, Operation};
use quench_runtime::typed_ir::Type;

pub(super) const BOOL_TYPE: Type = Type::language(quench_runtime::ValueType::Boolean);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RegRep {
    Int32,
    Bool,
    Float64 { lua_float: bool },
    Tagged,
}

impl RegRep {
    pub const fn clif_type(self) -> ir::Type {
        match self {
            Self::Int32 => types::I32,
            Self::Bool => types::I8,
            Self::Float64 { .. } => types::F64,
            Self::Tagged => types::I64,
        }
    }

    pub fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Int32, Self::Int32) => Self::Int32,
            (Self::Bool, Self::Bool) => Self::Bool,
            (Self::Int32, Self::Float64 { lua_float: false })
            | (Self::Float64 { lua_float: false }, Self::Int32) => {
                Self::Float64 { lua_float: false }
            }
            (Self::Float64 { lua_float: a }, Self::Float64 { lua_float: b }) => {
                Self::Float64 { lua_float: a || b }
            }
            _ => Self::Tagged,
        }
    }
}

pub struct ArrayHoist {
    pub register: Register,
    pub writable: bool,
    pub wide_expected: bool,
    pub needs_array_kind: bool,
}

pub struct LoopPlan {
    pub reps: Box<[RegRep]>,
    pub reachable: BitSet,
    pub modified_regs: BitSet,
    pub branch_targets: BitSet,
    pub wrapping_i32: BitSet,
    pub param_reps: Box<[RegRep]>,
    pub return_rep: RegRep,
    pub invariant_objects: Box<[(Register, ShapeId)]>,
    pub invariant_arrays: Box<[ArrayHoist]>,
    pub exact_mode: bool,
    pub has_stores: bool,
}

impl LoopPlan {
    pub fn rep(&self, reg: Register) -> RegRep {
        self.reps.get(reg.index()).copied().unwrap_or(RegRep::Tagged)
    }
}

pub fn analyze(snapshot: &LoopSnapshot) -> LoopPlan {
    let count = usize::from(snapshot.register_count);
    let (reachable, branch_targets) = compute_cfg(snapshot);
    let exact_mode = detect_exact_mode(snapshot, &reachable);
    let wrapping_i32 = compute_wrapping_i32(snapshot, &reachable);
    let mut reps = init_entry_reps(snapshot, count, exact_mode);
    let mut modified_regs = BitSet::new(count);
    let return_rep = solve_reps(
        snapshot,
        &reachable,
        &wrapping_i32,
        exact_mode,
        &mut reps,
        &mut modified_regs,
    );
    let finalized: Box<[RegRep]> = reps.into_iter().map(|r| r.unwrap_or(RegRep::Tagged)).collect();
    let param_reps = snapshot
        .param_regs
        .iter()
        .map(|&r| finalized.get(usize::from(r)).copied().unwrap_or(RegRep::Tagged))
        .collect();
    let invariant_objects = snapshot
        .invariant_shapes
        .iter()
        .copied()
        .filter(|(r, _)| !modified_regs.contains(r.index()))
        .collect();
    let invariant_arrays =
        collect_invariant_arrays(snapshot, &reachable, &modified_regs, exact_mode, &finalized);
    let has_stores = detect_loop_stores(snapshot, &reachable);
    LoopPlan {
        reps: finalized,
        reachable,
        modified_regs,
        branch_targets,
        wrapping_i32,
        param_reps,
        return_rep,
        invariant_objects,
        invariant_arrays,
        exact_mode,
        has_stores,
    }
}

fn solve_reps(
    snapshot: &LoopSnapshot,
    reachable: &BitSet,
    wrapping_i32: &BitSet,
    exact_mode: bool,
    reps: &mut [Option<RegRep>],
    modified: &mut BitSet,
) -> RegRep {
    let constant_at = |idx: usize| snapshot.constant_at(idx);
    let ctx = DecodeContext {
        constants: &[],
        constant_at: Some(&constant_at),
        method_sites: &snapshot.method_sites,
    };
    let mut return_rep: Option<RegRep> = None;
    let mut changed = true;
    while changed {
        changed = false;
        for off in 0..snapshot.instructions.len() {
            if !reachable.contains(off) || !snapshot.admitted.contains(off) {
                continue;
            }
            if let Some(inline) = &snapshot.inline {
                if let Some(guard) = inline.marker(off) {
                    changed |= propagate_marker_reps(guard, reps, modified);
                    continue;
                }
                if let Some(ret) = inline.inlined_return(off) {
                    let op = super::input::decode_ujit_op::<u64, (), _>(
                        snapshot.instructions[off],
                        ctx,
                        (|| (), ()),
                    )
                    .map(|(op, _)| op);
                    changed |= propagate_return_rep(ret, op.as_ref(), reps, modified);
                    continue;
                }
            }
            if let Some(call) = super::input::lookup_sorted(&snapshot.direct_calls, off) {
                changed |= propagate_direct_call_rep(snapshot, call, reps, modified, &mut return_rep);
                continue;
            }
            let pc = snapshot.header + off as u32;
            let insn = snapshot.instructions[off];
            if let Some((op, returns)) =
                super::input::decode_ujit_op::<u64, (), _>(insn, ctx, (|| (), ()))
            {
                changed |=
                    transfer_op(snapshot, wrapping_i32, exact_mode, (off, pc), &op, reps, modified);
                if returns {
                    let r = reps
                        .get(insn.result_register().index())
                        .copied()
                        .flatten()
                        .unwrap_or(RegRep::Tagged);
                    changed |= join_opt(&mut return_rep, r);
                } else if let Operation::Return { source } = op {
                    let r = reps.get(source.index()).copied().flatten().unwrap_or(RegRep::Tagged);
                    changed |= join_opt(&mut return_rep, r);
                }
            }
        }
    }
    return_rep.unwrap_or(RegRep::Tagged)
}

fn join_opt(slot: &mut Option<RegRep>, incoming: RegRep) -> bool {
    let next = match *slot {
        Some(prev) => prev.join(incoming),
        None => incoming,
    };
    let changed = *slot != Some(next);
    *slot = Some(next);
    changed
}

fn propagate_direct_call_rep(
    snapshot: &LoopSnapshot,
    call: &super::calls::DirectCallSite,
    reps: &mut [Option<RegRep>],
    modified: &mut BitSet,
    return_rep: &mut Option<RegRep>,
) -> bool {
    let mut changed = false;
    match call.target {
        super::calls::DirectCallTarget::SelfRecursive { .. } => {
            for (i, &arg_reg) in call.args.iter().enumerate() {
                if let Some(&param_reg) = snapshot.param_regs.get(i) {
                    let arg_rep = reps
                        .get(arg_reg.index())
                        .copied()
                        .flatten()
                        .unwrap_or(RegRep::Tagged);
                    changed |= join_reg(reps, modified, Register::from_raw(param_reg), arg_rep);
                }
            }
            if !call.returns
                && let Some(res_rep) = *return_rep
            {
                changed |= join_reg(reps, modified, call.result, res_rep);
            }
        }
        super::calls::DirectCallTarget::CrossFunction { .. } => {
            if call.returns {
                changed |= join_opt(return_rep, RegRep::Tagged);
            } else {
                changed |= join_reg(reps, modified, call.result, RegRep::Tagged);
            }
        }
    }
    changed
}

fn compute_wrapping_i32(snapshot: &LoopSnapshot, reachable: &BitSet) -> BitSet {
    let len = snapshot.instructions.len();
    let reg_count = usize::from(snapshot.register_count);
    let constant_at = |idx: usize| snapshot.constant_at(idx);
    let ctx = DecodeContext {
        constants: &[],
        constant_at: Some(&constant_at),
        method_sites: &snapshot.method_sites,
    };
    let ops: Vec<Option<Operation<u64, ()>>> = (0..len)
        .map(|off| {
            if !reachable.contains(off) || !snapshot.admitted.contains(off) {
                return None;
            }
            super::input::decode_ujit_op::<u64, (), _>(snapshot.instructions[off], ctx, (|| (), ()))
                .map(|(op, _)| op)
        })
        .collect();
    let mut wrapping = BitSet::new(len);
    let mut changed = true;
    while changed {
        changed = false;
        let mut non_wrap_use = BitSet::new(reg_count);
        let mut any_use = BitSet::new(reg_count);
        for (off, op_opt) in ops.iter().enumerate() {
            let Some(op) = op_opt else { continue };
            let is_wrap_consumer = wrapping.contains(off) || is_wrapping_consumer_op(op);
            for_each_read_reg(op, |reg| {
                let idx = reg.index();
                if idx < reg_count {
                    any_use.insert(idx);
                    if !is_wrap_consumer {
                        non_wrap_use.insert(idx);
                    }
                }
            });
            if let Some(call) = super::input::lookup_sorted(&snapshot.direct_calls, off) {
                for &r in &call.args {
                    if r.index() < reg_count {
                        any_use.insert(r.index());
                        non_wrap_use.insert(r.index());
                    }
                }
            }
            if let Some(math) = super::input::lookup_sorted(&snapshot.math_calls, snapshot.header + off as u32) {
                for r in [Some(math.callee), Some(math.first), math.second].into_iter().flatten() {
                    if r.index() < reg_count {
                        any_use.insert(r.index());
                        non_wrap_use.insert(r.index());
                    }
                }
            }
            if let Some(guard) = snapshot.inline.as_ref().and_then(|m| m.marker(off)) {
                for &(_, src_opt) in &guard.args {
                    if let Some(r) = src_opt
                        && r.index() < reg_count
                    {
                        any_use.insert(r.index());
                        non_wrap_use.insert(r.index());
                    }
                }
            }
            if let Operation::Call(_) = op {
                let known_math = super::input::lookup_sorted(&snapshot.math_calls, snapshot.header + off as u32).is_some();
                let known_direct = super::input::lookup_sorted(&snapshot.direct_calls, off).is_some();
                if !known_math && !known_direct {
                    return BitSet::new(len);
                }
            }
            if matches!(op, Operation::CountedLoop(_)) {
                return BitSet::new(len);
            }
        }
        // Only treat a register's arithmetic def as wrapping when it has >=1 use and NO non-wrapping use.
        for (off, op_opt) in ops.iter().enumerate() {
            if wrapping.contains(off) {
                continue;
            }
            let Some(Operation::Number(NumberOperation::Arithmetic(a))) = op_opt else {
                continue;
            };
            if a.mode != ArithmeticMode::Exact
                && a.operation != quench_runtime::vm::operations::NumberArithmetic::Divide
                && any_use.contains(a.destination.index())
                && !non_wrap_use.contains(a.destination.index())
            {
                wrapping.insert(off);
                changed = true;
            }
        }
    }
    wrapping
}

fn is_wrapping_consumer_op(op: &Operation<u64, ()>) -> bool {
    match op {
        Operation::Number(NumberOperation::Bitwise(b)) => b.mode != ArithmeticMode::Exact,
        Operation::Number(
            NumberOperation::BitwiseNot(_)
            | NumberOperation::Mask { .. }
            | NumberOperation::Imul(_),
        ) => true,
        _ => false,
    }
}

fn for_each_read_reg(op: &Operation<u64, ()>, mut f: impl FnMut(Register)) {
    let reg = |o: Operand, f: &mut dyn FnMut(Register)| {
        if let Some(r) = o.register_index() {
            f(r);
        }
    };
    match *op {
        Operation::Move { source, .. }
        | Operation::LogicalNot { source, .. }
        | Operation::Return { source }
        | Operation::JumpIf { register: source, .. }
        | Operation::TypeofIndex { source, .. }
        | Operation::TypeofTest { source, .. } => f(source),
        Operation::Equality { left, right, .. } => {
            reg(left, &mut f);
            reg(right, &mut f);
        }
        Operation::CompareJump { left, right, .. } => {
            reg(left, &mut f);
            reg(right, &mut f);
        }
        Operation::GetField { base, .. } => {
            if let Some(r) = base.register_index() {
                f(r);
            }
        }
        Operation::SetField { base, value, .. } => {
            if let Some(r) = base {
                f(r);
            }
            f(value);
        }
        Operation::ElementRead { base, key, .. } => {
            f(base);
            reg(key, &mut f);
        }
        Operation::ElementWrite { base, key, value, .. } => {
            f(base);
            f(key);
            f(value);
        }
        Operation::Number(num) => for_each_number_read(num, &mut f),
        _ => {}
    }
}

fn for_each_number_read(num: NumberOperation, f: &mut dyn FnMut(Register)) {
    let op = |o: Operand, f: &mut dyn FnMut(Register)| {
        if let Some(r) = o.register_index() {
            f(r);
        }
    };
    match num {
        NumberOperation::Arithmetic(a) => { op(a.left, f); op(a.right, f); }
        NumberOperation::Bitwise(b) => { op(b.left, f); op(b.right, f); }
        NumberOperation::Remainder(r) => { op(r.left, f); op(r.right, f); }
        NumberOperation::Relation(r) => { op(r.left, f); op(r.right, f); }
        NumberOperation::RelationValue(r) => { op(r.left, f); op(r.right, f); }
        NumberOperation::Extreme(e) => { op(e.left, f); op(e.right, f); }
        NumberOperation::Imul(i) => { op(i.left, f); op(i.right, f); }
        NumberOperation::Unary(u) => op(u.source, f),
        NumberOperation::BitwiseNot(b) => op(b.source, f),
        NumberOperation::Mask { source, .. } => f(source),
        NumberOperation::IncDec(id) => f(id.source),
        NumberOperation::ToNumeric(t) => f(t.source),
        NumberOperation::Math(m) => op(m.source, f),
        NumberOperation::IntCase(c) => op(c.source, f),
    }
}

fn propagate_marker_reps(
    guard: &super::inline::CallSiteGuard,
    reps: &mut [Option<RegRep>],
    modified: &mut BitSet,
) -> bool {
    let mut changed = false;
    for &(dst, src_opt) in &guard.args {
        let src = src_opt
            .and_then(|s| reps.get(s.index()).copied().flatten())
            .unwrap_or(RegRep::Tagged);
        changed |= join_reg(reps, modified, dst, src);
    }
    changed
}

fn propagate_return_rep(
    ret: super::inline::InlinedReturn,
    op: Option<&Operation<u64, ()>>,
    reps: &mut [Option<RegRep>],
    modified: &mut BitSet,
) -> bool {
    if ret.return_pc.is_some() {
        return false;
    }
    if let (Some(dst), Some(Operation::Return { source })) = (ret.result, op) {
        let src = reps.get(source.index()).copied().flatten().unwrap_or(RegRep::Tagged);
        return join_reg(reps, modified, dst, src);
    }
    false
}

fn compute_cfg(snapshot: &LoopSnapshot) -> (BitSet, BitSet) {
    let len = snapshot.instructions.len();
    let mut reachable = BitSet::new(len);
    let mut targets = BitSet::new(len);
    targets.insert(0);
    let mut stack = vec![0usize];
    while let Some(off) = stack.pop() {
        if !reachable.insert(off) || !snapshot.admitted.contains(off) {
            continue;
        }
        if let Some(ret) = snapshot.inline.as_ref().and_then(|m| m.inlined_return(off)) {
            if ret.return_pc.is_none() && ret.continuation < len {
                targets.insert(ret.continuation);
                if !reachable.contains(ret.continuation) {
                    stack.push(ret.continuation);
                }
            }
            continue;
        }
        let pc = snapshot.header as usize + off;
        for_each_instruction_successor(pc, snapshot.instructions[off], |succ| {
            if let Some(next) = succ.checked_sub(snapshot.header as usize)
                && next < len
            {
                if next != off + 1 {
                    targets.insert(next);
                }
                if !reachable.contains(next) {
                    stack.push(next);
                }
            }
        });
    }
    (reachable, targets)
}

fn detect_exact_mode(snapshot: &LoopSnapshot, reachable: &BitSet) -> bool {
    let constant_at = |idx: usize| snapshot.constant_at(idx);
    let ctx = DecodeContext {
        constants: &[],
        constant_at: Some(&constant_at),
        method_sites: &snapshot.method_sites,
    };
    for off in 0..snapshot.instructions.len() {
        if !reachable.contains(off) {
            continue;
        }
        let op = super::input::decode_ujit_op::<u64, (), _>(
            snapshot.instructions[off],
            ctx,
            (|| (), ()),
        )
        .map(|(op, _)| op);
        let is_exact = match op {
            Some(Operation::CountedLoop(_)) => true,
            Some(Operation::Number(NumberOperation::Arithmetic(a))) => {
                a.mode == ArithmeticMode::Exact
            }
            Some(Operation::Number(NumberOperation::Unary(u))) => {
                u.mode == ArithmeticMode::Exact
            }
            _ => false,
        };
        if is_exact {
            return true;
        }
    }
    false
}

fn init_entry_reps(
    snapshot: &LoopSnapshot,
    count: usize,
    exact_mode: bool,
) -> Vec<Option<RegRep>> {
    (0..count)
        .map(|idx| {
            if !snapshot.is_live_at(snapshot.header, idx as u16) {
                return None;
            }
            let ty = snapshot.entry_types.get(idx).copied().unwrap_or(Type::ANY);
            Some(if ty == Type::INT32 {
                RegRep::Int32
            } else if ty == BOOL_TYPE {
                RegRep::Bool
            } else if ty.is_subtype(Type::NUMBER) {
                RegRep::Float64 { lua_float: exact_mode }
            } else {
                RegRep::Tagged
            })
        })
        .collect()
}

pub(super) fn join_reg(
    reps: &mut [Option<RegRep>],
    modified: &mut BitSet,
    reg: Register,
    incoming: RegRep,
) -> bool {
    let idx = reg.index();
    if idx >= reps.len() {
        return false;
    }
    modified.insert(idx);
    let next = match reps[idx] {
        Some(prev) => prev.join(incoming),
        None => incoming,
    };
    let changed = reps[idx] != Some(next);
    reps[idx] = Some(next);
    changed
}

pub(super) fn operand_rep(
    snapshot: &LoopSnapshot,
    reps: &[Option<RegRep>],
    op: Operand,
    exact_mode: bool,
) -> Option<RegRep> {
    if let Some(reg) = op.register_index() {
        return reps.get(reg.index()).copied().flatten();
    }
    if op.kind() == Some(quench_runtime::bytecode::OperandKind::Constant) {
        return Some(
            snapshot
                .constant_value(usize::from(op.payload()))
                .map_or(RegRep::Tagged, |val| rep_of_value(val, exact_mode)),
        );
    }
    Some(RegRep::Tagged)
}

pub(super) fn rep_of_value(val: quench_runtime::value::Value, exact_mode: bool) -> RegRep {
    if val.as_int().is_some() {
        RegRep::Int32
    } else if val.as_bool().is_some() {
        RegRep::Bool
    } else if val.as_number().is_some() {
        RegRep::Float64 { lua_float: exact_mode }
    } else {
        RegRep::Tagged
    }
}

struct ArrayAcc {
    register: Register,
    writable: bool,
    writes_bool: bool,
    writes_float: bool,
    needs_array_kind: bool,
}

fn collect_invariant_arrays(
    snapshot: &LoopSnapshot,
    reachable: &BitSet,
    modified_regs: &BitSet,
    exact_mode: bool,
    reps: &[RegRep],
) -> Box<[ArrayHoist]> {
    let mut bases: Vec<ArrayAcc> = Vec::new();
    let constant_at = |idx: usize| snapshot.constant_at(idx);
    let ctx = DecodeContext {
        constants: &[],
        constant_at: Some(&constant_at),
        method_sites: &snapshot.method_sites,
    };
    for off in 0..snapshot.instructions.len() {
        if !reachable.contains(off) || !snapshot.admitted.contains(off) {
            continue;
        }
        let op = super::input::decode_ujit_op::<u64, (), _>(
            snapshot.instructions[off],
            ctx,
            (|| (), ()),
        )
        .map(|(op, _)| op);
        let within = snapshot.within_bounds.contains(off);
        note_array_use(op, modified_regs, reps, within, &mut bases);
    }
    bases
        .into_iter()
        .map(|acc| ArrayHoist {
            register: acc.register,
            writable: acc.writable,
            wide_expected: acc.writable && (acc.writes_bool || (exact_mode && !acc.writes_float)),
            needs_array_kind: acc.needs_array_kind,
        })
        .collect()
}

fn array_slot(bases: &mut Vec<ArrayAcc>, register: Register) -> &mut ArrayAcc {
    if let Some(pos) = bases.iter().position(|entry| entry.register == register) {
        return &mut bases[pos];
    }
    bases.push(ArrayAcc {
        register,
        writable: false,
        writes_bool: false,
        writes_float: false,
        needs_array_kind: false,
    });
    bases.last_mut().expect("pushed array slot")
}

fn note_array_use(
    op: Option<Operation<u64, ()>>,
    modified_regs: &BitSet,
    reps: &[RegRep],
    within: bool,
    bases: &mut Vec<ArrayAcc>,
) {
    match op {
        Some(Operation::ElementRead { base, .. }) if !modified_regs.contains(base.index()) => {
            let entry = array_slot(bases, base);
            entry.needs_array_kind |= within;
        }
        Some(Operation::ElementWrite { base, value, .. })
            if !modified_regs.contains(base.index()) =>
        {
            let entry = array_slot(bases, base);
            entry.writable = true;
            entry.needs_array_kind |= within;
            match reps.get(value.index()).copied().unwrap_or(RegRep::Tagged) {
                RegRep::Bool => entry.writes_bool = true,
                RegRep::Float64 { .. } => entry.writes_float = true,
                _ => {}
            }
        }
        _ => {}
    }
}

fn detect_loop_stores(snapshot: &LoopSnapshot, reachable: &BitSet) -> bool {
    let constant_at = |idx: usize| snapshot.constant_at(idx);
    let ctx = DecodeContext {
        constants: &[],
        constant_at: Some(&constant_at),
        method_sites: &snapshot.method_sites,
    };
    for off in 0..snapshot.instructions.len() {
        if !reachable.contains(off) || !snapshot.admitted.contains(off) {
            continue;
        }
        if matches!(
            super::input::decode_ujit_op::<u64, (), _>(
                snapshot.instructions[off],
                ctx,
                (|| (), ()),
            )
            .map(|(op, _)| op),
            Some(Operation::ElementWrite { .. } | Operation::SetField { .. })
        ) {
            return true;
        }
    }
    false
}
