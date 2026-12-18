//! Unary and binary expression lowering with inline integer/float fast paths.

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::types::{I64, I8};
use cranelift_codegen::ir::{self, InstBuilder, MemFlagsData};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::Module;
use quench_lua::ast::{BinOp, UnOp};

use crate::abi::{ARR_LEN_OFF, INT_NIL_SENTINEL, QNAN_TAG_MIN, STR_LEN_OFF, TAG_INT, VAL_NIL};
use crate::hir::*;
use crate::types::ValType;

use super::expr::emit_expr;
use super::func::{
    convert_repr, make_arr_base, tag_of_ir, to_bool, to_val, val_to_f64, ExprVal, FuncState, Repr,
};
use super::{emit, CodegenCtx};

const POWER_SQUARE: i64 = 2;
const LUA_SHIFT_BITS: i64 = 64;

pub(super) fn emit_unary(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    op: UnOp,
    inner: &IrExpr,
) -> ExprVal {
    let ev = emit_expr(ctx, fs, b, fidx, inner);
    match op {
        UnOp::Not => {
            let bv = to_bool(b, ev);
            let one = emit(b).iconst(I8, 1);
            let inv = emit(b).bxor(bv, one);
            ExprVal { val: inv, repr: Repr::Bool, ty: ValType::Bool }
        }
        UnOp::Neg => emit_unary_neg(ctx, b, ev),
        UnOp::BitNot => emit_unary_bnot(ctx, b, ev),
        UnOp::Len => emit_unary_len(ctx, b, ev),
    }
}

fn emit_unary_neg(ctx: &mut CodegenCtx<'_>, b: &mut FunctionBuilder<'_>, ev: ExprVal) -> ExprVal {
    match ev.repr {
        Repr::I64 => ExprVal { val: emit(b).ineg(ev.val), repr: Repr::I64, ty: ValType::Int },
        Repr::F64 => ExprVal { val: emit(b).fneg(ev.val), repr: Repr::F64, ty: ValType::Float },
        _ => {
            let v = to_val(b, ev);
            let fref = ctx.module.declare_func_in_func(ctx.rt.neg, b.func);
            let inst = emit(b).call(fref, &[v]);
            ExprVal { val: b.inst_results(inst)[0], repr: Repr::Val, ty: ev.ty }
        }
    }
}

fn emit_unary_bnot(ctx: &mut CodegenCtx<'_>, b: &mut FunctionBuilder<'_>, ev: ExprVal) -> ExprVal {
    if ev.repr == Repr::I64 {
        return ExprVal { val: emit(b).bnot(ev.val), repr: Repr::I64, ty: ValType::Int };
    }
    let v = to_val(b, ev);
    let fref = ctx.module.declare_func_in_func(ctx.rt.bnot, b.func);
    let inst = emit(b).call(fref, &[v]);
    ExprVal { val: b.inst_results(inst)[0], repr: Repr::Val, ty: ValType::Int }
}

fn emit_unary_len(ctx: &mut CodegenCtx<'_>, b: &mut FunctionBuilder<'_>, ev: ExprVal) -> ExprVal {
    if ev.ty == ValType::Str {
        let arr_val = to_val(b, ev);
        let ptr = make_arr_base(b, arr_val);
        let len = emit(b).load(I64, MemFlagsData::trusted(), ptr, STR_LEN_OFF as i32);
        return ExprVal { val: len, repr: Repr::I64, ty: ValType::Int };
    }
    if matches!(ev.ty, ValType::Arr(_, false, _, _)) {
        let ptr = make_arr_base(b, ev.val);
        let stored = emit(b).load(I64, MemFlagsData::trusted(), ptr, ARR_LEN_OFF as i32);
        let valid = emit(b).icmp_imm_s(IntCC::SignedGreaterThanOrEqual, stored, 0);
        let (fast_blk, slow_blk, merge) = (b.create_block(), b.create_block(), b.create_block());
        b.append_block_param(merge, I64);
        emit(b).brif(valid, fast_blk, &[], slow_blk, &[]);
        b.switch_to_block(fast_blk);
        b.seal_block(fast_blk);
        emit(b).jump(merge, &[stored.into()]);
        b.switch_to_block(slow_blk);
        b.seal_block(slow_blk);
        let fref = ctx.module.declare_func_in_func(ctx.rt.arr_len, b.func);
        let inst = emit(b).call(fref, &[ev.val]);
        let slow_v = b.inst_results(inst)[0];
        emit(b).jump(merge, &[slow_v.into()]);
        b.switch_to_block(merge);
        b.seal_block(merge);
        return ExprVal { val: b.block_params(merge)[0], repr: Repr::I64, ty: ValType::Int };
    }
    let v = to_val(b, ev);
    let fref = ctx.module.declare_func_in_func(ctx.rt.len, b.func);
    let inst = emit(b).call(fref, &[v]);
    ExprVal { val: b.inst_results(inst)[0], repr: Repr::Val, ty: ValType::Int }
}

pub(super) fn emit_binary(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    op: BinOp,
    left: &IrExpr,
    right: &IrExpr,
) -> ExprVal {
    match op {
        BinOp::And | BinOp::Or => emit_logic(ctx, fs, b, fidx, op, left, right),
        _ => emit_binary_eager(ctx, fs, b, fidx, op, left, right),
    }
}

fn expr_is_guaranteed_int(ctx: &CodegenCtx<'_>, fidx: usize, expr: &IrExpr) -> bool {
    match expr {
        IrExpr::Int(_) => true,
        IrExpr::Local(l) => ctx.facts.local_types[fidx][l.0 as usize] == ValType::Int,
        IrExpr::Global(g) => ctx.facts.global_types[g.0 as usize] == ValType::Int,
        _ => false,
    }
}

fn expr_is_guaranteed_bool(ctx: &CodegenCtx<'_>, fidx: usize, expr: &IrExpr) -> bool {
    match expr {
        IrExpr::Bool(_) | IrExpr::Unary { op: UnOp::Not, .. } => true,
        IrExpr::Local(l) => ctx.facts.local_types[fidx][l.0 as usize] == ValType::Bool,
        IrExpr::Binary { op, left, right } => {
            is_cmp_op(*op)
                || (matches!(op, BinOp::And | BinOp::Or)
                    && expr_is_guaranteed_bool(ctx, fidx, left)
                    && expr_is_guaranteed_bool(ctx, fidx, right))
        }
        _ => false,
    }
}

fn emit_logic(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    op: BinOp,
    left: &IrExpr,
    right: &IrExpr,
) -> ExprVal {
    let lev = emit_expr(ctx, fs, b, fidx, left);
    if op == BinOp::Or && lev.ty == ValType::IntOrNil && expr_is_guaranteed_int(ctx, fidx, right) {
        return emit_or_int_or_nil(ctx, fs, b, fidx, lev, right);
    }
    if lev.repr == Repr::Bool && expr_is_guaranteed_bool(ctx, fidx, right) {
        return emit_logic_bool(ctx, fs, b, fidx, op, lev.val, right);
    }
    let cond = to_bool(b, lev);
    let rhs_blk = b.create_block();
    let keep_blk = b.create_block();
    let merge = b.create_block();
    b.append_block_param(merge, I64);
    if op == BinOp::And {
        emit(b).brif(cond, rhs_blk, &[], keep_blk, &[]);
    } else {
        emit(b).brif(cond, keep_blk, &[], rhs_blk, &[]);
    }
    b.switch_to_block(keep_blk);
    b.seal_block(keep_blk);
    let lv = to_val(b, lev);
    emit(b).jump(merge, &[lv.into()]);
    b.switch_to_block(rhs_blk);
    b.seal_block(rhs_blk);
    let saved_nn = fs.proven_non_nil.len();
    let rev = emit_expr(ctx, fs, b, fidx, right);
    fs.proven_non_nil.truncate(saved_nn);
    let rv = to_val(b, rev);
    emit(b).jump(merge, &[rv.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    ExprVal { val: b.block_params(merge)[0], repr: Repr::Val, ty: lev.ty.join(rev.ty) }
}

fn emit_logic_bool(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    op: BinOp,
    lb: ir::Value,
    right: &IrExpr,
) -> ExprVal {
    let rhs_blk = b.create_block();
    let keep_blk = b.create_block();
    let merge = b.create_block();
    b.append_block_param(merge, I8);
    if op == BinOp::And {
        emit(b).brif(lb, rhs_blk, &[], keep_blk, &[]);
    } else {
        emit(b).brif(lb, keep_blk, &[], rhs_blk, &[]);
    }
    b.switch_to_block(keep_blk);
    b.seal_block(keep_blk);
    emit(b).jump(merge, &[lb.into()]);
    b.switch_to_block(rhs_blk);
    b.seal_block(rhs_blk);
    let saved_nn = fs.proven_non_nil.len();
    let rev = emit_expr(ctx, fs, b, fidx, right);
    fs.proven_non_nil.truncate(saved_nn);
    let rb = to_bool(b, rev);
    emit(b).jump(merge, &[rb.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    ExprVal { val: b.block_params(merge)[0], repr: Repr::Bool, ty: ValType::Bool }
}

fn emit_or_int_or_nil(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    lev: ExprVal,
    right: &IrExpr,
) -> ExprVal {
    let nil = emit(b).iconst(I64, VAL_NIL as i64);
    let is_nil = emit(b).icmp(IntCC::Equal, lev.val, nil);
    let int_blk = b.create_block();
    let rhs_blk = b.create_block();
    let merge = b.create_block();
    b.append_block_param(merge, I64);
    emit(b).brif(is_nil, rhs_blk, &[], int_blk, &[]);
    b.switch_to_block(int_blk);
    b.seal_block(int_blk);
    let li = convert_repr(b, ExprVal { repr: Repr::Val, ty: ValType::Int, ..lev }, Repr::I64);
    emit(b).jump(merge, &[li.into()]);
    b.switch_to_block(rhs_blk);
    b.seal_block(rhs_blk);
    let saved_nn = fs.proven_non_nil.len();
    let rev = emit_expr(ctx, fs, b, fidx, right);
    fs.proven_non_nil.truncate(saved_nn);
    let ri = convert_repr(b, rev, Repr::I64);
    emit(b).jump(merge, &[ri.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    ExprVal { val: b.block_params(merge)[0], repr: Repr::I64, ty: ValType::Int }
}

fn emit_binary_eager(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    op: BinOp,
    left: &IrExpr,
    right: &IrExpr,
) -> ExprVal {
    let lev = emit_expr(ctx, fs, b, fidx, left);
    let rev = emit_expr(ctx, fs, b, fidx, right);
    if op == BinOp::Concat {
        let args = [to_val(b, lev), to_val(b, rev)];
        let fref = ctx.module.declare_func_in_func(ctx.rt.str_concat, b.func);
        let inst = emit(b).call(fref, &args);
        return ExprVal { val: b.inst_results(inst)[0], repr: Repr::Val, ty: ValType::Str };
    }
    if is_cmp_op(op) {
        return emit_cmp(ctx, b, op, lev, rev, (left, right));
    }
    emit_arith_or_bit(ctx, b, op, lev, rev, right)
}

fn emit_arith_or_bit(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    op: BinOp,
    lev: ExprVal,
    rev: ExprVal,
    right_hir: &IrExpr,
) -> ExprVal {
    match op {
        BinOp::Div => {
            let lf = val_to_f64(ctx, b, lev);
            let rf = val_to_f64(ctx, b, rev);
            ExprVal { val: emit(b).fdiv(lf, rf), repr: Repr::F64, ty: ValType::Float }
        }
        BinOp::Pow => emit_pow(ctx, b, lev, rev, right_hir),
        BinOp::Add | BinOp::Sub | BinOp::Mul => emit_add_sub_mul(ctx, b, op, lev, rev),
        BinOp::IDiv => emit_idiv(ctx, b, lev, rev, right_hir),
        BinOp::Mod => emit_mod(ctx, b, lev, rev, right_hir),
        BinOp::Band | BinOp::Bor | BinOp::Bxor => emit_bitwise(ctx, b, op, lev, rev),
        BinOp::Shl | BinOp::Shr => {
            if lev.repr == Repr::I64 && rev.repr == Repr::I64 {
                let v = emit_shift_i64(b, op, lev.val, rev.val, right_hir);
                return ExprVal { val: v, repr: Repr::I64, ty: ValType::Int };
            }
            let sym = if op == BinOp::Shl { ctx.rt.shl } else { ctx.rt.shr };
            call_rt_binop(ctx, b, sym, lev, rev, ValType::Int)
        }
        _ => call_rt_binop(ctx, b, ctx.rt.add, lev, rev, ValType::Any),
    }
}

pub(super) fn emit_shift_i64(
    b: &mut FunctionBuilder<'_>,
    op: BinOp,
    x: ir::Value,
    s: ir::Value,
    right_hir: &IrExpr,
) -> ir::Value {
    if let IrExpr::Int(k) = *right_hir
        && (0..LUA_SHIFT_BITS).contains(&k)
    {
        return if op == BinOp::Shl { emit(b).ishl_imm_s(x, k) } else { emit(b).ushr_imm_u(x, k) };
    }
    let neg_s = emit(b).ineg(s);
    let is_neg = emit(b).icmp_imm_s(IntCC::SignedLessThan, s, 0);
    let shifted = if op == BinOp::Shl {
        let sh_l = emit(b).ishl(x, s);
        let sh_r = emit(b).ushr(x, neg_s);
        emit(b).select(is_neg, sh_r, sh_l)
    } else {
        let sh_r = emit(b).ushr(x, s);
        let sh_l = emit(b).ishl(x, neg_s);
        emit(b).select(is_neg, sh_l, sh_r)
    };
    let abs_s = emit(b).select(is_neg, neg_s, s);
    let in_range = emit(b).icmp_imm_u(IntCC::UnsignedLessThan, abs_s, LUA_SHIFT_BITS);
    let zero = emit(b).iconst(I64, 0);
    emit(b).select(in_range, shifted, zero)
}

fn emit_pow(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    lev: ExprVal,
    rev: ExprVal,
    right_hir: &IrExpr,
) -> ExprVal {
    if matches!(right_hir, IrExpr::Int(k) if *k == POWER_SQUARE) {
        let lf = val_to_f64(ctx, b, lev);
        return ExprVal { val: emit(b).fmul(lf, lf), repr: Repr::F64, ty: ValType::Float };
    }
    call_rt_binop(ctx, b, ctx.rt.pow, lev, rev, ValType::Float)
}

fn emit_idiv(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    lev: ExprVal,
    rev: ExprVal,
    right_hir: &IrExpr,
) -> ExprVal {
    if lev.repr == Repr::I64
        && let IrExpr::Int(k) = *right_hir
        && k > 0
    {
        if (k as u64).is_power_of_two() {
            let val = emit(b).sshr_imm_s(lev.val, i64::from(k.trailing_zeros()));
            return ExprVal { val, repr: Repr::I64, ty: ValType::Int };
        }
        let kv = emit(b).iconst(I64, k);
        let q = emit(b).sdiv(lev.val, kv);
        let r = emit(b).srem(lev.val, kv);
        let r_neg = emit(b).icmp_imm_s(IntCC::SignedLessThan, r, 0);
        let q_sub = emit(b).iadd_imm_s(q, -1);
        let val = emit(b).select(r_neg, q_sub, q);
        return ExprVal { val, repr: Repr::I64, ty: ValType::Int };
    }
    call_rt_binop(ctx, b, ctx.rt.idiv, lev, rev, ValType::Any)
}

fn emit_mod(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    lev: ExprVal,
    rev: ExprVal,
    right_hir: &IrExpr,
) -> ExprVal {
    if lev.repr == Repr::I64
        && let IrExpr::Int(k) = *right_hir
        && k > 0
    {
        if (k as u64).is_power_of_two() {
            return ExprVal { val: emit(b).band_imm_s(lev.val, k - 1), repr: Repr::I64, ty: ValType::Int };
        }
        let kv = emit(b).iconst(I64, k);
        let r = emit(b).srem(lev.val, kv);
        let r_neg = emit(b).icmp_imm_s(IntCC::SignedLessThan, r, 0);
        let adj = emit(b).iadd(r, kv);
        let val = emit(b).select(r_neg, adj, r);
        return ExprVal { val, repr: Repr::I64, ty: ValType::Int };
    }
    call_rt_binop(ctx, b, ctx.rt.rmod, lev, rev, ValType::Any)
}

fn emit_bitwise(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    op: BinOp,
    lev: ExprVal,
    rev: ExprVal,
) -> ExprVal {
    if lev.repr == Repr::I64 && rev.repr == Repr::I64 {
        let val = match op {
            BinOp::Band => emit(b).band(lev.val, rev.val),
            BinOp::Bor => emit(b).bor(lev.val, rev.val),
            _ => emit(b).bxor(lev.val, rev.val),
        };
        return ExprVal { val, repr: Repr::I64, ty: ValType::Int };
    }
    let sym = match op {
        BinOp::Band => ctx.rt.band,
        BinOp::Bor => ctx.rt.bor,
        _ => ctx.rt.bxor,
    };
    call_rt_binop(ctx, b, sym, lev, rev, ValType::Int)
}

fn emit_add_sub_mul(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    op: BinOp,
    lev: ExprVal,
    rev: ExprVal,
) -> ExprVal {
    if lev.repr == Repr::I64 && rev.repr == Repr::I64 {
        let res = i64_arith(b, op, lev.val, rev.val);
        return ExprVal { val: res, repr: Repr::I64, ty: ValType::Int };
    }
    if matches!(lev.repr, Repr::F64 | Repr::I64) && matches!(rev.repr, Repr::F64 | Repr::I64) {
        let lf = val_to_f64(ctx, b, lev);
        let rf = val_to_f64(ctx, b, rev);
        let res = f64_arith(b, op, lf, rf);
        return ExprVal { val: res, repr: Repr::F64, ty: ValType::Float };
    }
    emit_add_sub_mul_mixed(ctx, b, op, lev, rev)
}

fn emit_add_sub_mul_mixed(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    op: BinOp,
    lev: ExprVal,
    rev: ExprVal,
) -> ExprVal {
    let rt_sym = match op {
        BinOp::Add => ctx.rt.add,
        BinOp::Sub => ctx.rt.sub,
        _ => ctx.rt.mul,
    };
    let can_int = may_be_int(lev) && may_be_int(rev);
    let can_flt = may_be_float(lev) && may_be_float(rev);
    let int_out = can_int
        && !can_flt
        && matches!(lev.ty, ValType::Int | ValType::IntOrNil)
        && matches!(rev.ty, ValType::Int | ValType::IntOrNil);
    if !can_int && !can_flt {
        return call_rt_binop(ctx, b, rt_sym, lev, rev, ValType::Any);
    }
    let merge = b.create_block();
    b.append_block_param(merge, I64);
    let slow = b.create_block();
    if can_int {
        let fast_i = b.create_block();
        let next = if can_flt { b.create_block() } else { slow };
        let both_int = check_both_int(b, lev, rev);
        emit(b).brif(both_int, fast_i, &[], next, &[]);
        b.switch_to_block(fast_i);
        b.seal_block(fast_i);
        let li = convert_repr(b, lev, Repr::I64);
        let ri = convert_repr(b, rev, Repr::I64);
        let raw = i64_arith(b, op, li, ri);
        let out_v = if int_out {
            raw
        } else {
            to_val(b, ExprVal { val: raw, repr: Repr::I64, ty: ValType::Int })
        };
        emit(b).jump(merge, &[out_v.into()]);
        if can_flt {
            b.switch_to_block(next);
            b.seal_block(next);
        }
    }
    if can_flt {
        let fast_f = b.create_block();
        let both_flt = check_both_float(b, lev, rev);
        emit(b).brif(both_flt, fast_f, &[], slow, &[]);
        b.switch_to_block(fast_f);
        b.seal_block(fast_f);
        let lf = convert_repr(b, lev, Repr::F64);
        let rf = convert_repr(b, rev, Repr::F64);
        let rf64 = f64_arith(b, op, lf, rf);
        let boxed = to_val(b, ExprVal { val: rf64, repr: Repr::F64, ty: ValType::Float });
        emit(b).jump(merge, &[boxed.into()]);
    }
    b.switch_to_block(slow);
    b.seal_block(slow);
    let slow_ev = call_rt_binop(ctx, b, rt_sym, lev, rev, ValType::Any);
    let slow_v = if int_out { convert_repr(b, slow_ev, Repr::I64) } else { slow_ev.val };
    emit(b).jump(merge, &[slow_v.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    if int_out {
        ExprVal { val: b.block_params(merge)[0], repr: Repr::I64, ty: ValType::Int }
    } else {
        ExprVal { val: b.block_params(merge)[0], repr: Repr::Val, ty: ValType::Any }
    }
}

fn i64_arith(b: &mut FunctionBuilder<'_>, op: BinOp, l: ir::Value, r: ir::Value) -> ir::Value {
    match op {
        BinOp::Add => emit(b).iadd(l, r),
        BinOp::Sub => emit(b).isub(l, r),
        _ => emit(b).imul(l, r),
    }
}

fn f64_arith(b: &mut FunctionBuilder<'_>, op: BinOp, l: ir::Value, r: ir::Value) -> ir::Value {
    match op {
        BinOp::Add => emit(b).fadd(l, r),
        BinOp::Sub => emit(b).fsub(l, r),
        _ => emit(b).fmul(l, r),
    }
}

fn is_single_byte_str(ctx: &CodegenCtx<'_>, expr: &IrExpr) -> bool {
    matches!(expr, IrExpr::Str(sid) if ctx.prog.strings[sid.0 as usize].len() == 1)
}

fn emit_cmp(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    op: BinOp,
    lev: ExprVal,
    rev: ExprVal,
    (left_hir, right_hir): (&IrExpr, &IrExpr),
) -> ExprVal {
    if lev.repr == Repr::I64 && rev.repr == Repr::I64 {
        let cc = i64_cmp_cc(op);
        return ExprVal { val: emit(b).icmp(cc, lev.val, rev.val), repr: Repr::Bool, ty: ValType::Bool };
    }
    if matches!(lev.repr, Repr::F64 | Repr::I64) && matches!(rev.repr, Repr::F64 | Repr::I64) {
        let lf = val_to_f64(ctx, b, lev);
        let rf = val_to_f64(ctx, b, rev);
        let cc = f64_cmp_cc(op);
        return ExprVal { val: emit(b).fcmp(cc, lf, rf), repr: Repr::Bool, ty: ValType::Bool };
    }
    if matches!(op, BinOp::Eq | BinOp::Ne)
        && let Some(ev) = try_emit_fast_eq(b, op, lev, rev)
    {
        return ev;
    }
    if matches!(op, BinOp::Eq | BinOp::Ne)
        && (is_single_byte_str(ctx, left_hir) || is_single_byte_str(ctx, right_hir))
    {
        let other_scalar = if is_single_byte_str(ctx, left_hir) {
            rev.repr != Repr::Val
        } else {
            lev.repr != Repr::Val
        };
        let val = if other_scalar {
            emit(b).iconst(I8, i64::from(op == BinOp::Ne))
        } else {
            emit(b).icmp(i64_cmp_cc(op), lev.val, rev.val)
        };
        return ExprVal { val, repr: Repr::Bool, ty: ValType::Bool };
    }
    emit_cmp_mixed(ctx, b, op, lev, rev)
}

fn may_be_str(ev: ExprVal) -> bool {
    matches!(ev.ty, ValType::Str | ValType::Any | ValType::Unknown)
}

fn try_emit_fast_eq(b: &mut FunctionBuilder<'_>, op: BinOp, lev: ExprVal, rev: ExprVal) -> Option<ExprVal> {
    let cc = i64_cmp_cc(op);
    if lev.ty == ValType::Nil || rev.ty == ValType::Nil {
        let other = if lev.ty == ValType::Nil { rev } else { lev };
        let val = if other.ty == ValType::Nil {
            emit(b).iconst(I8, i64::from(op == BinOp::Eq))
        } else if other.repr == Repr::IntOrNil {
            emit(b).icmp_imm_s(cc, other.val, INT_NIL_SENTINEL)
        } else if other.repr != Repr::Val {
            emit(b).iconst(I8, i64::from(op == BinOp::Ne))
        } else {
            emit(b).icmp_imm_s(cc, other.val, VAL_NIL as i64)
        };
        return Some(ExprVal { val, repr: Repr::Bool, ty: ValType::Bool });
    }
    if lev.repr == Repr::Bool && rev.repr == Repr::Bool {
        return Some(ExprVal { val: emit(b).icmp(cc, lev.val, rev.val), repr: Repr::Bool, ty: ValType::Bool });
    }
    if lev.ty == ValType::Bool
        || rev.ty == ValType::Bool
        || (!may_be_str(lev) && !may_be_str(rev) && !may_be_float(lev) && !may_be_float(rev))
    {
        let lv = to_val(b, lev);
        let rv = to_val(b, rev);
        return Some(ExprVal { val: emit(b).icmp(cc, lv, rv), repr: Repr::Bool, ty: ValType::Bool });
    }
    None
}

fn emit_cmp_mixed(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    op: BinOp,
    lev: ExprVal,
    rev: ExprVal,
) -> ExprVal {
    let (norm_op, a, c) = normalize_cmp(op, lev, rev);
    let can_int = may_be_int(a) && may_be_int(c);
    let can_flt = may_be_float(a) && may_be_float(c);
    if !can_int && !can_flt {
        let bv = call_rt_cmp(ctx, b, norm_op, a, c);
        return ExprVal { val: bv, repr: Repr::Bool, ty: ValType::Bool };
    }
    let merge = b.create_block();
    b.append_block_param(merge, I8);
    let slow = b.create_block();
    if can_int {
        let fast_i = b.create_block();
        let next = if can_flt { b.create_block() } else { slow };
        let both_int = check_both_int(b, a, c);
        emit(b).brif(both_int, fast_i, &[], next, &[]);
        b.switch_to_block(fast_i);
        b.seal_block(fast_i);
        let ai = convert_repr(b, a, Repr::I64);
        let ci = convert_repr(b, c, Repr::I64);
        let fb = emit(b).icmp(i64_cmp_cc(norm_op), ai, ci);
        emit(b).jump(merge, &[fb.into()]);
        if can_flt {
            b.switch_to_block(next);
            b.seal_block(next);
        }
    }
    if can_flt {
        let fast_f = b.create_block();
        let both_flt = check_both_float(b, a, c);
        emit(b).brif(both_flt, fast_f, &[], slow, &[]);
        b.switch_to_block(fast_f);
        b.seal_block(fast_f);
        let af = convert_repr(b, a, Repr::F64);
        let cf = convert_repr(b, c, Repr::F64);
        let fb = emit(b).fcmp(f64_cmp_cc(norm_op), af, cf);
        emit(b).jump(merge, &[fb.into()]);
    }
    b.switch_to_block(slow);
    b.seal_block(slow);
    let sb = call_rt_cmp(ctx, b, norm_op, a, c);
    emit(b).jump(merge, &[sb.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    ExprVal { val: b.block_params(merge)[0], repr: Repr::Bool, ty: ValType::Bool }
}

fn call_rt_cmp(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    op: BinOp,
    a: ExprVal,
    c: ExprVal,
) -> ir::Value {
    let sym = match op {
        BinOp::Eq | BinOp::Ne => ctx.rt.val_eq,
        BinOp::Lt => ctx.rt.val_lt,
        _ => ctx.rt.val_le,
    };
    let args = [to_val(b, a), to_val(b, c)];
    let fref = ctx.module.declare_func_in_func(sym, b.func);
    let call_inst = emit(b).call(fref, &args);
    let res = b.inst_results(call_inst)[0];
    if op == BinOp::Ne {
        let one = emit(b).iconst(I8, 1);
        emit(b).bxor(res, one)
    } else {
        res
    }
}

fn call_rt_binop(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    sym: cranelift_module::FuncId,
    l: ExprVal,
    r: ExprVal,
    ty: ValType,
) -> ExprVal {
    let args = [to_val(b, l), to_val(b, r)];
    let fref = ctx.module.declare_func_in_func(sym, b.func);
    let inst = emit(b).call(fref, &args);
    ExprVal { val: b.inst_results(inst)[0], repr: Repr::Val, ty }
}

fn may_be_int(ev: ExprVal) -> bool {
    matches!(ev.repr, Repr::I64 | Repr::IntOrNil)
        || matches!(ev.ty, ValType::Int | ValType::IntOrNil | ValType::Any | ValType::Unknown)
}

fn may_be_float(ev: ExprVal) -> bool {
    matches!(ev.repr, Repr::F64) || matches!(ev.ty, ValType::Float | ValType::Any | ValType::Unknown)
}

fn is_ev_int(b: &mut FunctionBuilder<'_>, ev: ExprVal) -> ir::Value {
    match ev.repr {
        Repr::I64 => emit(b).iconst(I8, 1),
        Repr::IntOrNil => emit(b).icmp_imm_s(IntCC::NotEqual, ev.val, INT_NIL_SENTINEL),
        Repr::Val => is_tag_int(b, ev.val),
        Repr::F64 | Repr::Bool => emit(b).iconst(I8, 0),
    }
}

fn check_both_int(b: &mut FunctionBuilder<'_>, a: ExprVal, c: ExprVal) -> ir::Value {
    match (a.repr == Repr::I64, c.repr == Repr::I64) {
        (true, true) => emit(b).iconst(I8, 1),
        (true, false) => is_ev_int(b, c),
        (false, true) => is_ev_int(b, a),
        (false, false) => {
            let ta = is_ev_int(b, a);
            let tc = is_ev_int(b, c);
            emit(b).band(ta, tc)
        }
    }
}

fn check_both_float(b: &mut FunctionBuilder<'_>, a: ExprVal, c: ExprVal) -> ir::Value {
    let fa = is_val_float(b, a);
    let fc = is_val_float(b, c);
    emit(b).band(fa, fc)
}

#[inline]
fn is_val_float(b: &mut FunctionBuilder<'_>, ev: ExprVal) -> ir::Value {
    match ev.repr {
        Repr::F64 => emit(b).iconst(I8, 1),
        Repr::I64 | Repr::IntOrNil | Repr::Bool => emit(b).iconst(I8, 0),
        Repr::Val => emit(b).icmp_imm_u(IntCC::UnsignedLessThan, ev.val, QNAN_TAG_MIN as i64),
    }
}

#[inline]
fn is_tag_int(b: &mut FunctionBuilder<'_>, v: ir::Value) -> ir::Value {
    let tag = tag_of_ir(b, v);
    emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_INT as i64)
}

fn is_cmp_op(op: BinOp) -> bool {
    matches!(op, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge)
}

fn normalize_cmp(op: BinOp, l: ExprVal, r: ExprVal) -> (BinOp, ExprVal, ExprVal) {
    match op {
        BinOp::Gt => (BinOp::Lt, r, l),
        BinOp::Ge => (BinOp::Le, r, l),
        _ => (op, l, r),
    }
}

fn i64_cmp_cc(op: BinOp) -> IntCC {
    match op {
        BinOp::Eq => IntCC::Equal,
        BinOp::Ne => IntCC::NotEqual,
        BinOp::Lt => IntCC::SignedLessThan,
        BinOp::Le => IntCC::SignedLessThanOrEqual,
        BinOp::Gt => IntCC::SignedGreaterThan,
        _ => IntCC::SignedGreaterThanOrEqual,
    }
}

fn f64_cmp_cc(op: BinOp) -> FloatCC {
    match op {
        BinOp::Eq => FloatCC::Equal,
        BinOp::Ne => FloatCC::NotEqual,
        BinOp::Lt => FloatCC::LessThan,
        BinOp::Le => FloatCC::LessThanOrEqual,
        BinOp::Gt => FloatCC::GreaterThan,
        _ => FloatCC::GreaterThanOrEqual,
    }
}
