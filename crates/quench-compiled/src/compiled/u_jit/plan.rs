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
    let mut reps = init_entry_reps(snapshot, count, exact_mode);
    let mut modified_regs = BitSet::new(count);
    solve_reps(snapshot, &reachable, exact_mode, &mut reps, &mut modified_regs);
    let finalized: Box<[RegRep]> = reps.into_iter().map(|r| r.unwrap_or(RegRep::Tagged)).collect();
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
        invariant_objects,
        invariant_arrays,
        exact_mode,
        has_stores,
    }
}

fn solve_reps(
    snapshot: &LoopSnapshot,
    reachable: &BitSet,
    exact_mode: bool,
    reps: &mut [Option<RegRep>],
    modified: &mut BitSet,
) {
    let constant_at = |idx: usize| snapshot.constant_at(idx);
    let ctx = DecodeContext {
        constants: &[],
        constant_at: Some(&constant_at),
        method_sites: &snapshot.method_sites,
    };
    let mut changed = true;
    while changed {
        changed = false;
        for off in 0..snapshot.instructions.len() {
            if !reachable.contains(off) || !snapshot.admitted.contains(off) {
                continue;
            }
            let pc = snapshot.header + off as u32;
            let insn = snapshot.instructions[off];
            if let Some(op) = Operation::<u64, ()>::decode_projected(insn, ctx, (|| (), ()), false) {
                changed |= transfer_op(snapshot, exact_mode, (off, pc), &op, reps, modified);
            }
        }
    }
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
        let op = Operation::<u64, ()>::decode_projected(
            snapshot.instructions[off],
            ctx,
            (|| (), ()),
            false,
        );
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
        let op = Operation::<u64, ()>::decode_projected(
            snapshot.instructions[off],
            ctx,
            (|| (), ()),
            false,
        );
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
            Operation::<u64, ()>::decode_projected(snapshot.instructions[off], ctx, (|| (), ()), false),
            Some(Operation::ElementWrite { .. } | Operation::SetField { .. })
        ) {
            return true;
        }
    }
    false
}
