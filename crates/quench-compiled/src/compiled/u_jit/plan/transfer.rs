//! Abstract transfer rules for `u-jit` SSA register representations.

use super::super::input::{FieldReadSnap, GlobalSnap, LoopSnapshot, lookup_sorted};
use super::{RegRep, operand_rep, rep_of_value};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{FieldLookup, Operand, Register};
use quench_runtime::staged::call_native::MathCall;
use quench_runtime::staged::meaning_facts::{counted_prep_parts, counted_step_parts};
use quench_runtime::staged::{
    ArithmeticMode, CallOperation, Domain, NumberOperation, Operation,
};
use quench_runtime::typed_ir::Type;
use quench_runtime::vm::operations::NumberArithmetic;

pub(super) fn transfer_op(
    snapshot: &LoopSnapshot,
    wrapping_i32: &BitSet,
    exact_mode: bool,
    (off, pc): (usize, u32),
    op: &Operation<u64, ()>,
    reps: &mut [Option<RegRep>],
    modified: &mut BitSet,
) -> bool {
    match *op {
        Operation::Move { destination, source } => {
            let src = reps.get(source.index()).copied().flatten().unwrap_or(RegRep::Tagged);
            super::join_reg(reps, modified, destination, src)
        }
        Operation::LoadConst { destination, constant } => {
            let rep = rep_of_value(constant.value, exact_mode);
            super::join_reg(reps, modified, destination, rep)
        }
        Operation::Number(num) => {
            transfer_number(snapshot, wrapping_i32, exact_mode, off, num, reps, modified)
        }
        Operation::CountedLoop(_) => transfer_counted_loop(op, reps, modified),
        Operation::ElementRead { destination, .. } => {
            let rep = typed_element_rep(snapshot, off);
            super::join_reg(reps, modified, destination, rep)
        }
        _ => transfer_op_other(snapshot, exact_mode, pc, op, reps, modified),
    }
}

fn typed_element_rep(snapshot: &LoopSnapshot, off: usize) -> RegRep {
    use quench_runtime::tier_surface::TypedArrayKind;
    match snapshot.typed_rows.get(off).copied().flatten() {
        Some(
            TypedArrayKind::Int8
            | TypedArrayKind::Uint8
            | TypedArrayKind::Uint8Clamped
            | TypedArrayKind::Int16
            | TypedArrayKind::Uint16
            | TypedArrayKind::Int32,
        ) => RegRep::Int32,
        Some(TypedArrayKind::Uint32 | TypedArrayKind::Float32 | TypedArrayKind::Float64) => {
            RegRep::Float64 { lua_float: false }
        }
        _ => RegRep::Tagged,
    }
}

fn transfer_op_other(
    snapshot: &LoopSnapshot,
    exact_mode: bool,
    pc: u32,
    op: &Operation<u64, ()>,
    reps: &mut [Option<RegRep>],
    modified: &mut BitSet,
) -> bool {
    match *op {
        Operation::LoadName { destination, .. } => {
            super::join_reg(reps, modified, destination, global_rep(snapshot, pc, exact_mode))
        }
        Operation::GetField { lookup, destination, .. } => {
            super::join_reg(reps, modified, destination, field_rep(snapshot, lookup, exact_mode))
        }
        Operation::Call(CallOperation::Site(site)) => {
            super::join_reg(reps, modified, site.result, math_rep(snapshot, reps, pc, exact_mode))
        }
        Operation::TypeofIndex { destination, .. } => {
            super::join_reg(reps, modified, destination, RegRep::Int32)
        }
        _ => transfer_tagged_dest(op, reps, modified),
    }
}

fn global_rep(snapshot: &LoopSnapshot, pc: u32, exact_mode: bool) -> RegRep {
    match lookup_sorted(&snapshot.globals, pc) {
        Some(&GlobalSnap::Constant(v)) | Some(&GlobalSnap::Held { value: v, .. }) => {
            rep_of_value(v, exact_mode)
        }
        None => RegRep::Tagged,
    }
}

fn field_rep(snapshot: &LoopSnapshot, lookup: FieldLookup, exact_mode: bool) -> RegRep {
    let FieldLookup::Atom { cache_site, .. } = lookup else {
        return RegRep::Tagged;
    };
    match lookup_sorted(&snapshot.field_reads, cache_site) {
        Some(FieldReadSnap::Own(e)) if e.ty.is_int32() => RegRep::Int32,
        Some(FieldReadSnap::Own(e)) if e.ty == super::BOOL_TYPE => RegRep::Bool,
        Some(FieldReadSnap::Own(e)) if e.ty.is_subtype(Type::NUMBER) => {
            RegRep::Float64 { lua_float: exact_mode }
        }
        Some(FieldReadSnap::ArrayLength) => RegRep::Int32,
        _ => RegRep::Tagged,
    }
}

fn math_rep(
    snapshot: &LoopSnapshot,
    reps: &[Option<RegRep>],
    pc: u32,
    exact_mode: bool,
) -> RegRep {
    use quench_runtime::staged::math::FloatUnary;
    match lookup_sorted(&snapshot.math_calls, pc) {
        Some(m) => match m.call {
            MathCall::Imul | MathCall::LeadingZeros => RegRep::Int32,
            MathCall::Unary(FloatUnary::Abs) if exact_mode => {
                match operand_rep(snapshot, reps, Operand::register(m.first), exact_mode) {
                    Some(RegRep::Int32) => RegRep::Int32,
                    Some(RegRep::Float64 { .. }) => RegRep::Float64 { lua_float: true },
                    _ => RegRep::Tagged,
                }
            }
            _ => RegRep::Float64 { lua_float: exact_mode },
        },
        None => RegRep::Tagged,
    }
}

fn transfer_tagged_dest(
    op: &Operation<u64, ()>,
    reps: &mut [Option<RegRep>],
    modified: &mut BitSet,
) -> bool {
    match *op {
        Operation::LogicalNot { destination, .. }
        | Operation::Equality { destination, .. }
        | Operation::TypeofTest { destination, .. } => {
            super::join_reg(reps, modified, destination, RegRep::Bool)
        }
        Operation::Void { destination }
        | Operation::LoadThis { destination }
        | Operation::LoadCapture { destination, .. }
        | Operation::LoadEnvLocal { destination, .. } => {
            super::join_reg(reps, modified, destination, RegRep::Tagged)
        }
        _ => false,
    }
}

fn transfer_number(
    snapshot: &LoopSnapshot,
    wrapping_i32: &BitSet,
    exact_mode: bool,
    off: usize,
    op: NumberOperation,
    reps: &mut [Option<RegRep>],
    modified: &mut BitSet,
) -> bool {
    let widened = snapshot.widened.contains(off);
    match op {
        NumberOperation::Arithmetic(a) => {
            let l = operand_rep(snapshot, reps, a.left, exact_mode);
            let r = operand_rep(snapshot, reps, a.right, exact_mode);
            let both_i32 = matches!((l, r), (Some(RegRep::Int32), Some(RegRep::Int32)));
            let rep = if wrapping_i32.contains(off) && both_i32 {
                RegRep::Int32
            } else {
                arith_result_rep(
                    snapshot,
                    reps,
                    (widened, exact_mode),
                    (a.left, a.right),
                    (a.domain, a.operation, a.mode),
                )
            };
            super::join_reg(reps, modified, a.destination, rep)
        }
        NumberOperation::Unary(u) => {
            let rep = unary_result_rep(snapshot, reps, widened, exact_mode, u.source, u.mode);
            super::join_reg(reps, modified, u.destination, rep)
        }
        NumberOperation::IncDec(id) => {
            let src = reps.get(id.source.index()).copied().flatten();
            let rep = int_or_float_rep(!widened && matches!(src, Some(RegRep::Int32)), exact_mode);
            super::join_reg(reps, modified, id.destination, rep)
        }
        NumberOperation::ToNumeric(t) => {
            let src = reps.get(t.source.index()).copied().flatten();
            let rep = int_or_float_rep(matches!(src, Some(RegRep::Int32)), exact_mode);
            super::join_reg(reps, modified, t.destination, rep)
        }
        other => transfer_other_number(other, exact_mode, reps, modified),
    }
}

fn arith_result_rep(
    snapshot: &LoopSnapshot,
    reps: &[Option<RegRep>],
    (widened, exact_mode): (bool, bool),
    (left, right): (Operand, Operand),
    (domain, operation, mode): (Domain, NumberArithmetic, ArithmeticMode),
) -> RegRep {
    let l = operand_rep(snapshot, reps, left, exact_mode);
    let r = operand_rep(snapshot, reps, right, exact_mode);
    let both_i32 = matches!((l, r), (Some(RegRep::Int32), Some(RegRep::Int32)));
    if domain == Domain::Int32 || (both_i32 && !widened && operation != NumberArithmetic::Divide) {
        RegRep::Int32
    } else if mode == ArithmeticMode::Exact {
        let any_float = matches!(l, Some(RegRep::Float64 { lua_float: true }))
            || matches!(r, Some(RegRep::Float64 { lua_float: true }));
        let is_body = matches!(snapshot.unit_kind, super::super::input::UnitKind::Body { .. });
        if operation == NumberArithmetic::Divide || any_float || !is_body {
            RegRep::Float64 { lua_float: true }
        } else {
            RegRep::Tagged
        }
    } else {
        RegRep::Float64 { lua_float: false }
    }
}

fn unary_result_rep(
    snapshot: &LoopSnapshot,
    reps: &[Option<RegRep>],
    widened: bool,
    exact_mode: bool,
    source: Operand,
    mode: ArithmeticMode,
) -> RegRep {
    let src = operand_rep(snapshot, reps, source, exact_mode);
    if !widened && matches!(src, Some(RegRep::Int32)) {
        RegRep::Int32
    } else {
        RegRep::Float64 { lua_float: mode == ArithmeticMode::Exact && exact_mode }
    }
}

fn int_or_float_rep(is_int: bool, lua_float: bool) -> RegRep {
    if is_int {
        RegRep::Int32
    } else {
        RegRep::Float64 { lua_float }
    }
}

fn transfer_other_number(
    op: NumberOperation,
    exact_mode: bool,
    reps: &mut [Option<RegRep>],
    modified: &mut BitSet,
) -> bool {
    let Some((dest, rep)) = other_number_dest_rep(op, exact_mode) else {
        return false;
    };
    super::join_reg(reps, modified, dest, rep)
}

fn other_number_dest_rep(op: NumberOperation, exact_mode: bool) -> Option<(Register, RegRep)> {
    match op {
        NumberOperation::Bitwise(b) => Some((b.destination, RegRep::Int32)),
        NumberOperation::BitwiseNot(b) => Some((b.destination, RegRep::Int32)),
        NumberOperation::Mask { destination, .. } => Some((destination, RegRep::Int32)),
        NumberOperation::Imul(i) => Some((i.destination, RegRep::Int32)),
        NumberOperation::Extreme(e) => {
            Some((e.destination, RegRep::Float64 { lua_float: exact_mode }))
        }
        NumberOperation::Math(m) => {
            Some((m.destination, RegRep::Float64 { lua_float: exact_mode }))
        }
        NumberOperation::Remainder(r) => {
            Some((r.destination, RegRep::Float64 { lua_float: r.mode == ArithmeticMode::Exact }))
        }
        NumberOperation::RelationValue(c) => Some((c.destination, RegRep::Bool)),
        _ => None,
    }
}

fn transfer_counted_loop(
    op: &Operation<u64, ()>,
    reps: &mut [Option<RegRep>],
    modified: &mut BitSet,
) -> bool {
    if let Some(w) = counted_prep_parts(Some(op)) {
        let int_prep =
            is_i32(reps, w.counter()) && is_i32(reps, w.step()) && is_i32(reps, w.limit());
        let rep = int_or_float_rep(int_prep, true);
        return super::join_reg(reps, modified, w.remaining(), rep)
            | super::join_reg(reps, modified, w.mode(), rep);
    }
    if let Some((w, register)) = counted_step_parts(Some(op)) {
        let int_step = is_i32(reps, w.counter())
            && is_i32(reps, w.step())
            && is_i32(reps, w.remaining())
            && is_i32(reps, w.mode());
        let rep = int_or_float_rep(int_step, true);
        return super::join_reg(reps, modified, w.counter(), rep)
            | super::join_reg(reps, modified, w.remaining(), rep)
            | super::join_reg(reps, modified, register, rep);
    }
    false
}

fn is_i32(reps: &[Option<RegRep>], reg: Register) -> bool {
    matches!(reps.get(reg.index()).copied().flatten(), Some(RegRep::Int32))
}
