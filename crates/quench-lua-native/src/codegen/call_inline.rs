//! Inline builtin and single-byte `string.sub` fast paths in Cranelift IR.

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::types::{I64, I8};
use cranelift_codegen::ir::{self, InstBuilder, MemFlagsData};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::Module;
use quench_lua::ast::BinOp;

use crate::abi::{
    I48_MAX, I48_MIN, STATIC_BYTE_STR_SHIFT, STR_HDR_OFF, STR_INLINE_DATA_OFF, STR_LEN_OFF,
    SUB_MASK, SUB_SHIFT, TAG_FN_BASE, TAG_INT, TAG_STR, TAG_STR_BASE, VAL_NIL,
};
use crate::hir::*;
use crate::types::ValType;

use super::call::{emit_method_slow, invoke_rooted_rt_call};
use super::expr::{emit_expr, load_root_or};
use super::func::{
    convert_repr, make_arr_base, push_temp_root, tag_of_ir, to_bool, to_val, val_to_f64,
    ExprVal, FuncState, Repr,
};
use super::{emit, CodegenCtx};

const BINARY_ARG_COUNT: usize = 2;
const TRIPLE_ARG_COUNT: usize = 3;
const ASSERT_TRAP_CODE: u8 = 1;
const HDR_SUB_BITS: i64 = (SUB_MASK << SUB_SHIFT) as i64;

pub(super) fn try_emit_builtin_fast(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    call: &IrCall,
    multi_ret: bool,
) -> Option<ExprVal> {
    if let Some(ev) = try_emit_str_sub_byte(ctx, fs, b, fidx, call) {
        return Some(ev);
    }
    if call.method.is_some() {
        return None;
    }
    let bf = resolve_builtin_callee(ctx, fidx, &call.callee)?;
    if multi_ret && bf == BuiltinFn::Assert && call.args.len() != 1 {
        return None;
    }
    dispatch_builtin_fast(ctx, fs, b, fidx, bf, &call.args).or_else(|| {
        super::call_fast::try_emit_builtin_extra(ctx, fs, b, fidx, call)
    })
}

fn resolve_builtin_callee(ctx: &CodegenCtx<'_>, fidx: usize, callee: &IrExpr) -> Option<BuiltinFn> {
    match callee {
        IrExpr::BuiltinFn(bf) => Some(*bf),
        IrExpr::Local(l) => match ctx.facts.local_types[fidx][l.0 as usize] {
            ValType::Builtin(bf) => Some(bf),
            _ => None,
        },
        IrExpr::Upval(u, false) => {
            let mut cur_f = fidx;
            let mut cur_u = u.0 as usize;
            loop {
                let cap = ctx.prog.funcs[cur_f].upvals.get(cur_u)?;
                let parent = ctx.prog.funcs[cur_f].parent?;
                if !cap.from_parent_upval {
                    return match ctx.facts.local_types[parent][cap.source_index as usize] {
                        ValType::Builtin(bf) => Some(bf),
                        _ => None,
                    };
                }
                cur_f = parent;
                cur_u = cap.source_index as usize;
            }
        }
        _ => None,
    }
}

fn dispatch_builtin_fast(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    bf: BuiltinFn,
    args: &[IrExpr],
) -> Option<ExprVal> {
    match bf {
        BuiltinFn::Assert if args.len() == 1 || (args.len() == BINARY_ARG_COUNT && is_pure_literal(&args[1])) => {
            Some(emit_assert_fast(ctx, fs, b, fidx, args))
        }
        BuiltinFn::MathAbs if args.len() == 1 => Some(emit_math_abs_fast(ctx, fs, b, fidx, &args[0])),
        BuiltinFn::MathFloor | BuiltinFn::MathCeil if args.len() == 1 => {
            Some(emit_floor_ceil_fast(ctx, fs, b, fidx, bf, &args[0]))
        }
        BuiltinFn::MathSqrt | BuiltinFn::MathSin | BuiltinFn::MathCos if args.len() == 1 => {
            Some(emit_unary_math_fast(ctx, fs, b, fidx, bf, &args[0]))
        }
        BuiltinFn::MathMin | BuiltinFn::MathMax if args.len() == BINARY_ARG_COUNT => {
            Some(emit_min_max_fast(ctx, fs, b, fidx, bf, &args[0], &args[1]))
        }
        BuiltinFn::BitBnot if args.len() == 1 => Some(emit_bnot_fast(ctx, fs, b, fidx, &args[0])),
        BuiltinFn::BitBand | BuiltinFn::BitBor | BuiltinFn::BitBxor | BuiltinFn::BitLshift | BuiltinFn::BitRshift
            if args.len() == BINARY_ARG_COUNT =>
        {
            Some(emit_bitwise_builtin_fast(ctx, fs, b, fidx, bf, &args[0], &args[1]))
        }
        _ => None,
    }
}

fn is_pure_literal(expr: &IrExpr) -> bool {
    matches!(expr, IrExpr::Nil | IrExpr::Bool(_) | IrExpr::Int(_) | IrExpr::Float(_) | IrExpr::Str(_))
}

fn emit_assert_fast(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    args: &[IrExpr],
) -> ExprVal {
    let ev0 = emit_expr(ctx, fs, b, fidx, &args[0]);
    let cond = to_bool(b, ev0);
    let (ok_blk, fail_blk) = (b.create_block(), b.create_block());
    emit(b).brif(cond, ok_blk, &[], fail_blk, &[]);
    b.switch_to_block(fail_blk);
    b.seal_block(fail_blk);
    let has_msg = emit(b).iconst(I8, i64::from(args.len() == BINARY_ARG_COUNT));
    let msg_v = if args.len() == BINARY_ARG_COUNT {
        let mev = emit_expr(ctx, fs, b, fidx, &args[1]);
        to_val(b, mev)
    } else {
        emit(b).iconst(I64, VAL_NIL as i64)
    };
    let fref = ctx.module.declare_func_in_func(ctx.rt.assert_fail, b.func);
    emit(b).call(fref, &[has_msg, msg_v]);
    emit(b).trap(ir::TrapCode::unwrap_user(ASSERT_TRAP_CODE));
    b.switch_to_block(ok_blk);
    b.seal_block(ok_blk);
    ev0
}

fn emit_math_abs_fast(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    arg: &IrExpr,
) -> ExprVal {
    let ev = emit_expr(ctx, fs, b, fidx, arg);
    match ev.repr {
        Repr::F64 => ExprVal { val: emit(b).fabs(ev.val), repr: Repr::F64, ty: ValType::Float },
        Repr::I64 => {
            let neg = emit(b).ineg(ev.val);
            let is_neg = emit(b).icmp_imm_s(IntCC::SignedLessThan, ev.val, 0);
            let val = emit(b).select(is_neg, neg, ev.val);
            ExprVal { val, repr: Repr::I64, ty: ValType::Int }
        }
        _ => call_builtin_one_val(ctx, fs, b, BuiltinFn::MathAbs, ev),
    }
}

fn emit_floor_ceil_fast(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    bf: BuiltinFn,
    arg: &IrExpr,
) -> ExprVal {
    let ev = emit_expr(ctx, fs, b, fidx, arg);
    if ev.repr == Repr::I64 {
        return ev;
    }
    if ev.repr != Repr::F64 {
        return call_builtin_one_val(ctx, fs, b, bf, ev);
    }
    let f = if bf == BuiltinFn::MathFloor { emit(b).floor(ev.val) } else { emit(b).ceil(ev.val) };
    let min_v = emit(b).f64const(I48_MIN as f64);
    let max_v = emit(b).f64const(I48_MAX as f64);
    let ge_min = emit(b).fcmp(FloatCC::GreaterThanOrEqual, f, min_v);
    let le_max = emit(b).fcmp(FloatCC::LessThanOrEqual, f, max_v);
    let fits = emit(b).band(ge_min, le_max);
    let (int_blk, flt_blk, merge) = (b.create_block(), b.create_block(), b.create_block());
    b.append_block_param(merge, I64);
    emit(b).brif(fits, int_blk, &[], flt_blk, &[]);
    b.switch_to_block(int_blk);
    b.seal_block(int_blk);
    let iv = emit(b).fcvt_to_sint(I64, f);
    let boxed = to_val(b, ExprVal { val: iv, repr: Repr::I64, ty: ValType::Int });
    emit(b).jump(merge, &[boxed.into()]);
    b.switch_to_block(flt_blk);
    b.seal_block(flt_blk);
    let bits = to_val(b, ExprVal { val: f, repr: Repr::F64, ty: ValType::Float });
    emit(b).jump(merge, &[bits.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    ExprVal { val: b.block_params(merge)[0], repr: Repr::Val, ty: ValType::Any }
}

fn emit_min_max_fast(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    bf: BuiltinFn,
    a0: &IrExpr,
    a1: &IrExpr,
) -> ExprVal {
    let saved = fs.temp_cursor;
    let e0_raw = emit_expr(ctx, fs, b, fidx, a0);
    let s0 = (e0_raw.repr == Repr::Val).then(|| push_temp_root(fs, b, e0_raw.val)).flatten();
    let e1 = emit_expr(ctx, fs, b, fidx, a1);
    let e0 = ExprVal { val: load_root_or(fs, b, s0, e0_raw.val), ..e0_raw };
    if e0.repr == Repr::I64 && e1.repr == Repr::I64 {
        fs.restore_temp_roots(b, saved);
        let cc = if bf == BuiltinFn::MathMin { IntCC::SignedLessThan } else { IntCC::SignedGreaterThan };
        let cmp = emit(b).icmp(cc, e1.val, e0.val);
        let val = emit(b).select(cmp, e1.val, e0.val);
        return ExprVal { val, repr: Repr::I64, ty: ValType::Int };
    }
    if matches!(e0.repr, Repr::F64 | Repr::I64) && matches!(e1.repr, Repr::F64 | Repr::I64) {
        fs.restore_temp_roots(b, saved);
        let fa = val_to_f64(ctx, b, e0);
        let fb = val_to_f64(ctx, b, e1);
        let cmp = if bf == BuiltinFn::MathMin {
            emit(b).fcmp(FloatCC::LessThan, fb, fa)
        } else {
            emit(b).fcmp(FloatCC::LessThan, fa, fb)
        };
        let val = emit(b).select(cmp, fb, fa);
        return ExprVal { val, repr: Repr::F64, ty: ValType::Float };
    }
    let s1 = (e1.repr == Repr::Val).then(|| push_temp_root(fs, b, e1.val)).flatten();
    let slots = [(to_val(b, e0), s0), (to_val(b, e1), s1)];
    let res = call_builtin_slots(ctx, fs, b, bf, &slots);
    fs.restore_temp_roots(b, saved);
    ExprVal { val: res, repr: Repr::Val, ty: ValType::Any }
}

fn emit_bnot_fast(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    arg: &IrExpr,
) -> ExprVal {
    let ev = emit_expr(ctx, fs, b, fidx, arg);
    if ev.repr == Repr::I64 {
        return ExprVal { val: emit(b).bnot(ev.val), repr: Repr::I64, ty: ValType::Int };
    }
    let fref = ctx.module.declare_func_in_func(ctx.rt.bnot, b.func);
    let raw = to_val(b, ev);
    let inst = emit(b).call(fref, &[raw]);
    ExprVal { val: b.inst_results(inst)[0], repr: Repr::Val, ty: ValType::Int }
}

fn emit_unary_math_fast(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    bf: BuiltinFn,
    arg: &IrExpr,
) -> ExprVal {
    let ev = emit_expr(ctx, fs, b, fidx, arg);
    let fv = val_to_f64(ctx, b, ev);
    let val = match bf {
        BuiltinFn::MathSqrt => emit(b).sqrt(fv),
        BuiltinFn::MathSin => call_f64_rt(ctx, b, ctx.rt.math_sin, fv),
        _ => call_f64_rt(ctx, b, ctx.rt.math_cos, fv),
    };
    ExprVal { val, repr: Repr::F64, ty: ValType::Float }
}

fn call_f64_rt(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    sym: cranelift_module::FuncId,
    arg: ir::Value,
) -> ir::Value {
    let fref = ctx.module.declare_func_in_func(sym, b.func);
    let call_inst = emit(b).call(fref, &[arg]);
    b.inst_results(call_inst)[0]
}

fn emit_bitwise_builtin_fast(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    bf: BuiltinFn,
    a0: &IrExpr,
    a1: &IrExpr,
) -> ExprVal {
    let saved = fs.temp_cursor;
    let e0_raw = emit_expr(ctx, fs, b, fidx, a0);
    let s0 = (e0_raw.repr == Repr::Val).then(|| push_temp_root(fs, b, e0_raw.val)).flatten();
    let e1 = emit_expr(ctx, fs, b, fidx, a1);
    let e0 = ExprVal { val: load_root_or(fs, b, s0, e0_raw.val), ..e0_raw };
    fs.restore_temp_roots(b, saved);
    if e0.repr == Repr::I64 && e1.repr == Repr::I64 {
        let val = match bf {
            BuiltinFn::BitBand => emit(b).band(e0.val, e1.val),
            BuiltinFn::BitBor => emit(b).bor(e0.val, e1.val),
            BuiltinFn::BitBxor => emit(b).bxor(e0.val, e1.val),
            BuiltinFn::BitLshift => super::expr_ops::emit_shift_i64(b, BinOp::Shl, e0.val, e1.val, a1),
            _ => super::expr_ops::emit_shift_i64(b, BinOp::Shr, e0.val, e1.val, a1),
        };
        return ExprVal { val, repr: Repr::I64, ty: ValType::Int };
    }
    let sym = match bf {
        BuiltinFn::BitBand => ctx.rt.band,
        BuiltinFn::BitBor => ctx.rt.bor,
        BuiltinFn::BitBxor => ctx.rt.bxor,
        BuiltinFn::BitLshift => ctx.rt.shl,
        _ => ctx.rt.shr,
    };
    let fref = ctx.module.declare_func_in_func(sym, b.func);
    let args = [to_val(b, e0), to_val(b, e1)];
    let call_inst = emit(b).call(fref, &args);
    ExprVal { val: b.inst_results(call_inst)[0], repr: Repr::Val, ty: ValType::Int }
}

fn call_builtin_one_val(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    bf: BuiltinFn,
    ev: ExprVal,
) -> ExprVal {
    let saved = fs.temp_cursor;
    let raw = to_val(b, ev);
    let slot = push_temp_root(fs, b, raw);
    let res = call_builtin_slots(ctx, fs, b, bf, &[(raw, slot)]);
    fs.restore_temp_roots(b, saved);
    ExprVal { val: res, repr: Repr::Val, ty: ValType::Any }
}

fn call_builtin_slots(
    ctx: &mut CodegenCtx<'_>,
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    bf: BuiltinFn,
    slots: &[(ir::Value, Option<usize>)],
) -> ir::Value {
    let gv = ctx.module.declare_data_in_func(ctx.rt.builtin_closures[bf as usize], b.func);
    let addr = emit(b).symbol_value(I64, gv);
    let tag = emit(b).iconst(I64, TAG_FN_BASE as i64);
    let cls = emit(b).bor(addr, tag);
    invoke_rooted_rt_call(ctx, fs, b, cls, None, slots, false)
}

fn match_str_sub_call<'a>(
    strings: &[Vec<u8>],
    call: &'a IrCall,
) -> Option<(Option<StrId>, &'a IrExpr, &'a IrExpr, &'a IrExpr)> {
    if let Some(m) = call.method
        && strings[m.0 as usize] == b"sub"
        && call.args.len() == BINARY_ARG_COUNT
    {
        return Some((Some(m), &call.callee, &call.args[0], &call.args[1]));
    }
    if call.method.is_none()
        && matches!(&*call.callee, IrExpr::BuiltinFn(BuiltinFn::StrSub))
        && call.args.len() == TRIPLE_ARG_COUNT
    {
        return Some((None, &call.args[0], &call.args[1], &call.args[2]));
    }
    None
}

fn try_emit_str_sub_byte(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    call: &IrCall,
) -> Option<ExprVal> {
    let (method, recv_e, i_e, j_e) = match_str_sub_call(&ctx.prog.strings, call)?;
    let saved = fs.temp_cursor;
    let s_ev = emit_expr(ctx, fs, b, fidx, recv_e);
    let s_raw = to_val(b, s_ev);
    let s_slot = push_temp_root(fs, b, s_raw);
    let i_ev_raw = emit_expr(ctx, fs, b, fidx, i_e);
    let i_slot = (i_ev_raw.repr == Repr::Val).then(|| push_temp_root(fs, b, i_ev_raw.val)).flatten();
    let j_ev_raw = emit_expr(ctx, fs, b, fidx, j_e);
    let j_slot = (j_ev_raw.repr == Repr::Val).then(|| push_temp_root(fs, b, j_ev_raw.val)).flatten();
    let s_cur = load_root_or(fs, b, s_slot, s_raw);
    let i_cur = ExprVal { val: load_root_or(fs, b, i_slot, i_ev_raw.val), ..i_ev_raw };
    let j_cur = ExprVal { val: load_root_or(fs, b, j_slot, j_ev_raw.val), ..j_ev_raw };
    let res = emit_str_sub_guarded(ctx, fs, b, method, (s_cur, s_slot), (i_cur, i_slot), (j_cur, j_slot));
    fs.restore_temp_roots(b, saved);
    let out_ty = if method.is_none() || s_ev.ty == ValType::Str { ValType::Str } else { ValType::Any };
    Some(ExprVal { val: res, repr: Repr::Val, ty: out_ty })
}

fn check_int_or_val(b: &mut FunctionBuilder<'_>, ev: ExprVal) -> ir::Value {
    match ev.repr {
        Repr::I64 => emit(b).iconst(I8, 1),
        Repr::Val => {
            let t = tag_of_ir(b, ev.val);
            emit(b).icmp_imm_s(IntCC::Equal, t, TAG_INT as i64)
        }
        Repr::F64 | Repr::Bool => emit(b).iconst(I8, 0),
    }
}

fn emit_str_sub_guarded(
    ctx: &mut CodegenCtx<'_>,
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    method: Option<StrId>,
    (s_cur, s_slot): (ir::Value, Option<usize>),
    (i_ev, i_slot): (ExprVal, Option<usize>),
    (j_ev, j_slot): (ExprVal, Option<usize>),
) -> ir::Value {
    let s_tag = tag_of_ir(b, s_cur);
    let is_str = emit(b).icmp_imm_s(IntCC::Equal, s_tag, TAG_STR as i64);
    let i_ok = check_int_or_val(b, i_ev);
    let j_ok = check_int_or_val(b, j_ev);
    let ij_ok = emit(b).band(i_ok, j_ok);
    let ok1 = emit(b).band(is_str, ij_ok);
    let (hdr_blk, fast_blk, slow_blk, merge) =
        (b.create_block(), b.create_block(), b.create_block(), b.create_block());
    b.append_block_param(merge, I64);
    emit(b).brif(ok1, hdr_blk, &[], slow_blk, &[]);
    let (s_ptr, idx0) = emit_str_sub_hdr_check(b, s_cur, i_ev, j_ev, (hdr_blk, fast_blk, slow_blk));
    emit_str_sub_fast_load(ctx, b, s_ptr, idx0, fast_blk, merge);
    b.switch_to_block(slow_blk);
    b.seal_block(slow_blk);
    let slow_v = emit_str_sub_slow(ctx, fs, b, method, (s_cur, s_slot), (i_ev, i_slot), (j_ev, j_slot));
    emit(b).jump(merge, &[slow_v.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    b.block_params(merge)[0]
}

fn emit_str_sub_hdr_check(
    b: &mut FunctionBuilder<'_>,
    s_cur: ir::Value,
    i_ev: ExprVal,
    j_ev: ExprVal,
    (hdr_blk, fast_blk, slow_blk): (ir::Block, ir::Block, ir::Block),
) -> (ir::Value, ir::Value) {
    b.switch_to_block(hdr_blk);
    b.seal_block(hdr_blk);
    let s_ptr = make_arr_base(b, s_cur);
    let hdr = emit(b).load(I64, MemFlagsData::trusted(), s_ptr, STR_HDR_OFF as i32);
    let sub_bits = emit(b).band_imm_s(hdr, HDR_SUB_BITS);
    let is_inline = emit(b).icmp_imm_s(IntCC::Equal, sub_bits, 0);
    let ii = convert_repr(b, i_ev, Repr::I64);
    let ji = convert_repr(b, j_ev, Repr::I64);
    let same_ij = emit(b).icmp(IntCC::Equal, ii, ji);
    let idx0 = emit(b).iadd_imm_s(ii, -1);
    let len = emit(b).load(I64, MemFlagsData::trusted(), s_ptr, STR_LEN_OFF as i32);
    let in_bounds = emit(b).icmp(IntCC::UnsignedLessThan, idx0, len);
    let inline_eq = emit(b).band(is_inline, same_ij);
    let ok2 = emit(b).band(inline_eq, in_bounds);
    emit(b).brif(ok2, fast_blk, &[], slow_blk, &[]);
    (s_ptr, idx0)
}

fn emit_str_sub_fast_load(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    s_ptr: ir::Value,
    idx0: ir::Value,
    fast_blk: ir::Block,
    merge: ir::Block,
) {
    b.switch_to_block(fast_blk);
    b.seal_block(fast_blk);
    let data_ptr = emit(b).iadd_imm_s(s_ptr, STR_INLINE_DATA_OFF as i64);
    let byte_ptr = emit(b).iadd(data_ptr, idx0);
    let byte_i8 = emit(b).load(I8, MemFlagsData::trusted(), byte_ptr, 0);
    let byte_u64 = emit(b).uextend(I64, byte_i8);
    let off = emit(b).ishl_imm_s(byte_u64, STATIC_BYTE_STR_SHIFT);
    let gv = ctx.module.declare_data_in_func(ctx.rt.ascii_singles, b.func);
    let base = emit(b).symbol_value(I64, gv);
    let addr = emit(b).iadd(base, off);
    let tag = emit(b).iconst(I64, TAG_STR_BASE as i64);
    let res = emit(b).bor(addr, tag);
    emit(b).jump(merge, &[res.into()]);
}

fn emit_str_sub_slow(
    ctx: &mut CodegenCtx<'_>,
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    method: Option<StrId>,
    (s_cur, s_slot): (ir::Value, Option<usize>),
    (i_ev, i_slot): (ExprVal, Option<usize>),
    (j_ev, j_slot): (ExprVal, Option<usize>),
) -> ir::Value {
    let i_val = to_val(b, i_ev);
    let j_val = to_val(b, j_ev);
    let all_slots = [(s_cur, s_slot), (i_val, i_slot), (j_val, j_slot)];
    if let Some(m) = method {
        emit_method_slow(ctx, fs, b, m, &all_slots, false)
    } else {
        call_builtin_slots(ctx, fs, b, BuiltinFn::StrSub, &all_slots)
    }
}
