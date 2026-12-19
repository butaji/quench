//! Control-flow statement emission (`if`, `while`, `repeat`, numeric `for`, generic `for-in`).

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::types::{F64, I64, I8};
use cranelift_codegen::ir::{self, InstBuilder, MemFlagsData, StackSlotData, StackSlotKind};
use cranelift_frontend::{FunctionBuilder, Variable};
use cranelift_module::Module;

use quench_lua::ast::{BinOp, UnOp};

use crate::abi::{
    ARR_BYTE_BOOL, ARR_CAP_OFF, ARR_DATA_OFF, BYTE_FALSE, BYTE_TRUE, PTR_ALIGN, TAG_INT, VAL_NIL,
};
use crate::hir::*;
use crate::types::ValType;

use super::func::{
    convert_repr, load_local_val, make_arr_base, store_local_val, tag_of_ir, to_bool, val_to_f64,
    ExprVal, FuncState, Repr,
};
use super::stmt::{emit_block, eval_rhs_list, load_extra_ret};
use super::{emit, CodegenCtx, STACK_ALIGN_SHIFT};

const FOR_IN_STATE_COUNT: usize = 3;
const FOR_IN_CALL_ARGS: usize = 2;
const MAX_HOIST_BODY_STMTS: usize = 16;

fn non_nil_local_from_cond(ctx: &CodegenCtx<'_>, fidx: usize, cond: &IrExpr, want_truthy: bool) -> Option<LocalId> {
    match (want_truthy, cond) {
        (true, IrExpr::Local(l)) => matches!(
            ctx.facts.local_types[fidx][l.0 as usize],
            ValType::Struct(..) | ValType::Arr(..) | ValType::SizedArr(..) | ValType::Table
        )
        .then_some(*l),
        (true, IrExpr::Binary { op: BinOp::Ne, left, right })
        | (false, IrExpr::Binary { op: BinOp::Eq, left, right }) => match (&**left, &**right) {
            (IrExpr::Local(l), IrExpr::Nil) | (IrExpr::Nil, IrExpr::Local(l)) => Some(*l),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn emit_if(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    branches: &[(IrExpr, IrBlock)],
    else_block: Option<&IrBlock>,
) -> bool {
    let merge = b.create_block();
    let mut all_terminated = true;
    for (cond_expr, body) in branches {
        let then_blk = b.create_block();
        let next_blk = b.create_block();
        let saved_cond = fs.proven_non_nil.len();
        emit_cond_branch(ctx, fs, b, fidx, cond_expr, then_blk, next_blk);
        fs.proven_non_nil.truncate(saved_cond);
        b.switch_to_block(then_blk);
        b.seal_block(then_blk);
        let saved_nn = fs.proven_non_nil.len();
        if let Some(lid) = non_nil_local_from_cond(ctx, fidx, cond_expr, true) {
            super::func::mark_proven_non_nil(ctx.prog, fs, fidx, lid);
        }
        let body_term = emit_block(ctx, fs, b, fidx, body);
        fs.proven_non_nil.truncate(saved_nn);
        if !body_term {
            emit(b).jump(merge, &[]);
            all_terminated = false;
        }
        b.switch_to_block(next_blk);
        b.seal_block(next_blk);
    }
    let saved_nn = fs.proven_non_nil.len();
    if branches.len() == 1
        && let Some(lid) = non_nil_local_from_cond(ctx, fidx, &branches[0].0, false)
    {
        super::func::mark_proven_non_nil(ctx.prog, fs, fidx, lid);
    }
    let else_term = else_block.is_some_and(|eb| emit_block(ctx, fs, b, fidx, eb));
    fs.proven_non_nil.truncate(saved_nn);
    if !else_term {
        emit(b).jump(merge, &[]);
        all_terminated = false;
    }
    b.seal_block(merge);
    if all_terminated {
        return true;
    }
    b.switch_to_block(merge);
    false
}

pub(super) fn emit_while(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    cond_expr: &IrExpr,
    body: &IrBlock,
) {
    if try_emit_hoisted_while(ctx, fs, b, fidx, cond_expr, body) {
        return;
    }
    emit_while_inner(ctx, fs, b, fidx, cond_expr, body);
}

fn emit_while_inner(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    cond_expr: &IrExpr,
    body: &IrBlock,
) {
    let hdr = b.create_block();
    let body_blk = b.create_block();
    let exit_blk = b.create_block();
    emit(b).jump(hdr, &[]);
    b.switch_to_block(hdr);
    let saved_cond = fs.proven_non_nil.len();
    emit_cond_branch(ctx, fs, b, fidx, cond_expr, body_blk, exit_blk);
    fs.proven_non_nil.truncate(saved_cond);
    b.switch_to_block(body_blk);
    b.seal_block(body_blk);
    let saved_nn = fs.proven_non_nil.len();
    if let Some(lid) = non_nil_local_from_cond(ctx, fidx, cond_expr, true) {
        super::func::mark_proven_non_nil(ctx.prog, fs, fidx, lid);
    }
    fs.loop_exits.push(exit_blk);
    let term = emit_block(ctx, fs, b, fidx, body);
    fs.loop_exits.pop();
    fs.proven_non_nil.truncate(saved_nn);
    if !term {
        emit(b).jump(hdr, &[]);
    }
    b.seal_block(hdr);
    b.switch_to_block(exit_blk);
    b.seal_block(exit_blk);
}

fn match_while_step(
    ctx: &CodegenCtx<'_>,
    fidx: usize,
    cond_expr: &IrExpr,
    body: &IrBlock,
) -> Option<(LocalId, LocalId, bool, LocalId, HoistPlan)> {
    if fs_disabled_body(ctx, fidx, body) {
        return None;
    }
    let (k_lid, stop_lid, is_le) = match cond_expr {
        IrExpr::Binary { op: op @ (BinOp::Le | BinOp::Lt), left, right } => match (&**left, &**right) {
            (IrExpr::Local(kl), IrExpr::Local(sl)) if kl != sl => (*kl, *sl, *op == BinOp::Le),
            _ => return None,
        },
        _ => return None,
    };
    let caps = &ctx.prog.funcs[fidx].local_captures;
    let tys = &ctx.facts.local_types[fidx];
    if tys[k_lid.0 as usize] != ValType::Int
        || tys[stop_lid.0 as usize] != ValType::Int
        || caps[k_lid.0 as usize] == CaptureKind::MutableBox
        || caps[stop_lid.0 as usize] == CaptureKind::MutableBox
    {
        return None;
    }
    let IrStmt::Assign { targets, values } = body.stmts.last()? else {
        return None;
    };
    let ([IrLValue::Local(tl)], [IrExpr::Binary { op: BinOp::Add, left, right }]) =
        (targets.as_slice(), values.as_slice())
    else {
        return None;
    };
    if *tl != k_lid {
        return None;
    }
    let step_lid = match (&**left, &**right) {
        (IrExpr::Local(a), IrExpr::Local(b)) if *a == k_lid && *b != k_lid => *b,
        (IrExpr::Local(a), IrExpr::Local(b)) if *b == k_lid && *a != k_lid => *a,
        _ => return None,
    };
    if tys[step_lid.0 as usize] != ValType::Int || caps[step_lid.0 as usize] == CaptureKind::MutableBox {
        return None;
    }
    let mut plan = HoistPlan::default();
    let mut reassigned = vec![false; ctx.prog.funcs[fidx].num_locals];
    let prefix = IrBlock { stmts: body.stmts[..body.stmts.len() - 1].to_vec() };
    scan_hoist_block(ctx, fidx, k_lid, &prefix, &mut plan, &mut reassigned);
    if reassigned[k_lid.0 as usize]
        || reassigned[stop_lid.0 as usize]
        || reassigned[step_lid.0 as usize]
        || plan.exact.is_empty()
    {
        return None;
    }
    plan.exact.retain(|(al, _, _)| !reassigned[al.0 as usize] && caps[al.0 as usize] != CaptureKind::MutableBox);
    if plan.exact.is_empty() {
        return None;
    }
    Some((k_lid, stop_lid, is_le, step_lid, plan))
}

fn fs_disabled_body(ctx: &CodegenCtx<'_>, fidx: usize, body: &IrBlock) -> bool {
    body.stmts.len() > MAX_HOIST_BODY_STMTS
        || body.stmts.is_empty()
        || super::budget::block_has_calls(body)
        || block_has_heap_alloc(ctx, fidx, body)
}

fn try_emit_hoisted_while(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    cond_expr: &IrExpr,
    body: &IrBlock,
) -> bool {
    let Some((k_lid, stop_lid, is_le, step_lid, plan)) = match_while_step(ctx, fidx, cond_expr, body) else {
        return false;
    };
    if !plan.exact.iter().all(|(al, _, _)| fs.hoisted_arr_ptrs.iter().any(|&(a, ..)| a == *al)) {
        return false;
    }
    let k_v = load_local_val(fs, b, k_lid).val;
    let stop_v = load_local_val(fs, b, stop_lid).val;
    let step_v = load_local_val(fs, b, step_lid).val;
    let hi_v = if is_le { stop_v } else { emit(b).iadd_imm_s(stop_v, -1) };
    let pos_step = emit(b).icmp_imm_s(IntCC::SignedGreaterThan, step_v, 0);
    let max_i64 = emit(b).iconst(I64, i64::MAX);
    let max_stop = emit(b).isub(max_i64, step_v);
    let no_ovf = emit(b).icmp(IntCC::SignedLessThanOrEqual, stop_v, max_stop);
    let mut all_ok = emit(b).band(pos_step, no_ovf);
    for &(al, _, off) in &plan.exact {
        let Some(&(_, _, _, cap_var)) = fs.hoisted_arr_ptrs.iter().find(|&&(a, ..)| a == al) else {
            return false;
        };
        let cap = b.use_var(cap_var);
        let k_adj = if off != 0 { emit(b).iadd_imm_s(k_v, off) } else { k_v };
        let hi_adj = if off != 0 { emit(b).iadd_imm_s(hi_v, off) } else { hi_v };
        let ge_1 = emit(b).icmp_imm_s(IntCC::SignedGreaterThanOrEqual, k_adj, 1);
        let in_cap = emit(b).icmp(IntCC::SignedLessThanOrEqual, hi_adj, cap);
        let ok = emit(b).band(ge_1, in_cap);
        all_ok = emit(b).band(all_ok, ok);
    }
    let (fast_blk, slow_blk, after_blk) = (b.create_block(), b.create_block(), b.create_block());
    emit(b).brif(all_ok, fast_blk, &[], slow_blk, &[]);
    b.switch_to_block(fast_blk);
    b.seal_block(fast_blk);
    let saved_arrs = fs.hoisted_arrs.len();
    for &(al, kind, off) in &plan.exact {
        if let Some(&(_, _, data_var, _)) = fs.hoisted_arr_ptrs.iter().find(|&&(a, ..)| a == al) {
            fs.hoisted_arrs.push((al, kind, data_var, k_lid, off));
        }
    }
    emit_while_inner(ctx, fs, b, fidx, cond_expr, body);
    fs.hoisted_arrs.truncate(saved_arrs);
    emit(b).jump(after_blk, &[]);
    b.switch_to_block(slow_blk);
    b.seal_block(slow_blk);
    emit_while_inner(ctx, fs, b, fidx, cond_expr, body);
    emit(b).jump(after_blk, &[]);
    b.switch_to_block(after_blk);
    b.seal_block(after_blk);
    true
}

pub(super) fn emit_repeat(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    body: &IrBlock,
    cond_expr: &IrExpr,
) {
    let loop_blk = b.create_block();
    let exit_blk = b.create_block();
    emit(b).jump(loop_blk, &[]);
    b.switch_to_block(loop_blk);
    let saved_nn = fs.proven_non_nil.len();
    fs.loop_exits.push(exit_blk);
    let term = emit_block(ctx, fs, b, fidx, body);
    fs.loop_exits.pop();
    fs.proven_non_nil.truncate(saved_nn);
    if !term {
        emit_cond_branch(ctx, fs, b, fidx, cond_expr, exit_blk, loop_blk);
    }
    b.seal_block(loop_blk);
    b.switch_to_block(exit_blk);
    b.seal_block(exit_blk);
}

fn emit_cond_branch(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    cond: &IrExpr,
    true_blk: ir::Block,
    false_blk: ir::Block,
) {
    if try_emit_hoisted_bool_cond(fs, b, cond, true_blk, false_blk) {
        return;
    }
    match cond {
        IrExpr::Binary { op: BinOp::And, left, right } => {
            let rhs_blk = b.create_block();
            emit_cond_branch(ctx, fs, b, fidx, left, rhs_blk, false_blk);
            b.switch_to_block(rhs_blk);
            b.seal_block(rhs_blk);
            emit_cond_branch(ctx, fs, b, fidx, right, true_blk, false_blk);
        }
        IrExpr::Binary { op: BinOp::Or, left, right } => {
            let rhs_blk = b.create_block();
            emit_cond_branch(ctx, fs, b, fidx, left, true_blk, rhs_blk);
            b.switch_to_block(rhs_blk);
            b.seal_block(rhs_blk);
            emit_cond_branch(ctx, fs, b, fidx, right, true_blk, false_blk);
        }
        IrExpr::Unary { op: UnOp::Not, expr: inner } => {
            emit_cond_branch(ctx, fs, b, fidx, inner, false_blk, true_blk);
        }
        _ => {
            let c_ev = super::expr::emit_expr(ctx, fs, b, fidx, cond);
            let bv = to_bool(b, c_ev);
            emit(b).brif(bv, true_blk, &[], false_blk, &[]);
        }
    }
}

pub(super) fn match_hoisted_idx_key(key: &IrExpr) -> Option<(LocalId, i64)> {
    match key {
        IrExpr::Local(kl) => Some((*kl, 0)),
        IrExpr::Binary { op: BinOp::Sub, left, right } => match (&**left, &**right) {
            (IrExpr::Local(kl), IrExpr::Int(1)) => Some((*kl, -1)),
            _ => None,
        },
        _ => None,
    }
}

fn try_emit_hoisted_bool_cond(
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    cond: &IrExpr,
    true_blk: ir::Block,
    false_blk: ir::Block,
) -> bool {
    let IrExpr::Index { table, key } = cond else {
        return false;
    };
    let IrExpr::Local(al) = &**table else {
        return false;
    };
    let Some((kl, off)) = match_hoisted_idx_key(key) else {
        return false;
    };
    let Some(&(_, _, data_var, _, _)) = fs
        .hoisted_arrs
        .iter()
        .find(|&&(a, k, _, v, o)| a == *al && k == ARR_BYTE_BOOL && v == kl && o == off)
    else {
        return false;
    };
    let kl_val = load_local_val(fs, b, kl);
    let base_i = convert_repr(b, kl_val, Repr::I64);
    let idx_i = if off != 0 { emit(b).iadd_imm_s(base_i, off) } else { base_i };
    let data_ptr = b.use_var(data_var);
    let ptr = emit(b).iadd(data_ptr, idx_i);
    let bv = emit(b).load(I8, MemFlagsData::trusted(), ptr, 0);
    let is_t = emit(b).icmp_imm_s(IntCC::Equal, bv, i64::from(BYTE_TRUE));
    emit(b).brif(is_t, true_blk, &[], false_blk, &[]);
    true
}

pub(super) fn emit_for_num(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    var: LocalId,
    start_e: &IrExpr,
    stop_e: &IrExpr,
    step_e: Option<&IrExpr>,
    body: &IrBlock,
) {
    let st = super::expr::emit_expr(ctx, fs, b, fidx, start_e);
    let sp = super::expr::emit_expr(ctx, fs, b, fidx, stop_e);
    let step_ev = match step_e {
        Some(s) => super::expr::emit_expr(ctx, fs, b, fidx, s),
        None => ExprVal { val: emit(b).iconst(I64, 1), repr: Repr::I64, ty: ValType::Int },
    };
    if st.repr == Repr::I64 && step_ev.repr == Repr::I64 {
        let static_step = match step_e {
            Some(IrExpr::Int(k)) => Some(*k),
            None => Some(1),
            _ => None,
        };
        let start_nonneg = matches!(start_e, IrExpr::Int(k) if *k >= 0);
        emit_for_num_int_dispatch(ctx, fs, b, fidx, var, st.val, start_nonneg, sp, step_ev.val, static_step, body);
    } else {
        emit_for_num_float(ctx, fs, b, fidx, var, st, sp, step_ev, body);
    }
}

fn match_bool_arr_fill(
    ctx: &CodegenCtx<'_>,
    fidx: usize,
    var: LocalId,
    start_nonneg: bool,
    static_step: Option<i64>,
    body: &IrBlock,
) -> Option<(LocalId, bool)> {
    if !start_nonneg || static_step != Some(1) || body.stmts.len() != 1 {
        return None;
    }
    let IrStmt::Assign { targets, values } = &body.stmts[0] else {
        return None;
    };
    if targets.len() != 1 || values.len() != 1 {
        return None;
    }
    let (IrLValue::Index { table: IrExpr::Local(arr), key }, IrExpr::Bool(bv)) =
        (&targets[0], &values[0])
    else {
        return None;
    };
    let IrExpr::Local(k) = &**key else {
        return None;
    };
    if *k != var || *arr == var {
        return None;
    }
    matches!(ctx.facts.local_types[fidx][arr.0 as usize], ValType::Arr(ARR_BYTE_BOOL, false, _, _))
        .then_some((*arr, *bv))
}

fn emit_for_num_int_dispatch(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    var: LocalId,
    start_i: ir::Value,
    start_nonneg: bool,
    sp: ExprVal,
    step_i: ir::Value,
    static_step: Option<i64>,
    body: &IrBlock,
) {
    let fill_match = match_bool_arr_fill(ctx, fidx, var, start_nonneg, static_step, body);
    if sp.repr == Repr::I64 {
        if let Some((arr_lid, bval)) = fill_match {
            emit_arr_fill_byte_call(ctx, fs, b, arr_lid, start_i, sp.val, bval);
        } else {
            emit_for_num_i64_loop(ctx, fs, b, fidx, var, start_i, sp.val, step_i, static_step, body);
        }
        return;
    }
    let tag = tag_of_ir(b, sp.val);
    let is_i = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_INT as i64);
    let int_blk = b.create_block();
    let flt_blk = b.create_block();
    let done = b.create_block();
    emit(b).brif(is_i, int_blk, &[], flt_blk, &[]);
    b.switch_to_block(int_blk);
    b.seal_block(int_blk);
    let stop_i = convert_repr(b, sp, Repr::I64);
    if let Some((arr_lid, bval)) = fill_match {
        emit_arr_fill_byte_call(ctx, fs, b, arr_lid, start_i, stop_i, bval);
    } else {
        emit_for_num_i64_loop(ctx, fs, b, fidx, var, start_i, stop_i, step_i, static_step, body);
    }
    emit(b).jump(done, &[]);
    b.switch_to_block(flt_blk);
    b.seal_block(flt_blk);
    let st_ev = ExprVal { val: start_i, repr: Repr::I64, ty: ValType::Int };
    let step_ev = ExprVal { val: step_i, repr: Repr::I64, ty: ValType::Int };
    emit_for_num_float(ctx, fs, b, fidx, var, st_ev, sp, step_ev, body);
    emit(b).jump(done, &[]);
    b.switch_to_block(done);
    b.seal_block(done);
}

fn emit_arr_fill_byte_call(
    ctx: &mut CodegenCtx<'_>,
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    arr_lid: LocalId,
    start_i: ir::Value,
    stop_i: ir::Value,
    bval: bool,
) {
    let arr_val = load_local_val(fs, b, arr_lid).val;
    let bv = emit(b).iconst(I8, i64::from(if bval { BYTE_TRUE } else { BYTE_FALSE }));
    let fref = ctx.module.declare_func_in_func(ctx.rt.arr_fill_byte, b.func);
    emit(b).call(fref, &[arr_val, start_i, stop_i, bv]);
}

fn emit_for_num_i64_loop(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    var: LocalId,
    start: ir::Value,
    stop: ir::Value,
    step: ir::Value,
    static_step: Option<i64>,
    body: &IrBlock,
) {
    let plan = collect_hoistable_arrs(ctx, fidx, var, body);
    if plan.exact.is_empty() && plan.ptrs.is_empty() {
        emit_for_num_i64_inner(ctx, fs, b, fidx, var, start, stop, step, static_step, body);
        return;
    }
    if plan.exact.is_empty() {
        let saved_ptrs = fs.hoisted_arr_ptrs.len();
        push_hoisted_ptr_vars(fs, b, &plan.ptrs);
        emit_for_num_i64_inner(ctx, fs, b, fidx, var, start, stop, step, static_step, body);
        fs.hoisted_arr_ptrs.truncate(saved_ptrs);
        return;
    }
    emit_guarded_hoisted_i64_loop(ctx, fs, b, fidx, var, (start, stop, step, static_step), body, &plan);
}

fn emit_guarded_hoisted_i64_loop(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    var: LocalId,
    (start, stop, step, static_step): (ir::Value, ir::Value, ir::Value, Option<i64>),
    body: &IrBlock,
    plan: &HoistPlan,
) {
    let all_ok = emit_hoist_precheck(fs, b, start, stop, step, static_step, &plan.exact);
    let (fast_blk, slow_blk, after_blk) = (b.create_block(), b.create_block(), b.create_block());
    emit(b).brif(all_ok, fast_blk, &[], slow_blk, &[]);
    b.switch_to_block(fast_blk);
    b.seal_block(fast_blk);
    let saved_arrs = fs.hoisted_arrs.len();
    let saved_ptrs = fs.hoisted_arr_ptrs.len();
    push_hoisted_ptr_vars(fs, b, &plan.ptrs);
    for &(al, kind, off) in &plan.exact {
        if let Some(&(_, _, data_var, _)) = fs.hoisted_arr_ptrs.iter().find(|&&(a, ..)| a == al) {
            fs.hoisted_arrs.push((al, kind, data_var, var, off));
        }
    }
    emit_for_num_i64_inner(ctx, fs, b, fidx, var, start, stop, step, static_step, body);
    fs.hoisted_arrs.truncate(saved_arrs);
    fs.hoisted_arr_ptrs.truncate(saved_ptrs);
    emit(b).jump(after_blk, &[]);
    b.switch_to_block(slow_blk);
    b.seal_block(slow_blk);
    emit_for_num_i64_inner(ctx, fs, b, fidx, var, start, stop, step, static_step, body);
    emit(b).jump(after_blk, &[]);
    b.switch_to_block(after_blk);
    b.seal_block(after_blk);
}

fn emit_hoist_precheck(
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    start: ir::Value,
    stop: ir::Value,
    step: ir::Value,
    static_step: Option<i64>,
    exact: &[(LocalId, u16, i64)],
) -> ir::Value {
    let mut all_ok = if static_step.is_some_and(|s| s > 0) {
        emit(b).iconst(I8, 1)
    } else {
        emit(b).icmp_imm_s(IntCC::SignedGreaterThan, step, 0)
    };
    for &(al, _, off) in exact {
        let start_adj = if off != 0 { emit(b).iadd_imm_s(start, off) } else { start };
        let stop_adj = if off != 0 { emit(b).iadd_imm_s(stop, off) } else { stop };
        let ge_1 = emit(b).icmp_imm_s(IntCC::SignedGreaterThanOrEqual, start_adj, 1);
        let arr_val = load_local_val(fs, b, al).val;
        let ptr = make_arr_base(b, arr_val);
        let cap = emit(b).load(I64, MemFlagsData::trusted(), ptr, ARR_CAP_OFF as i32);
        let in_cap = emit(b).icmp(IntCC::SignedLessThanOrEqual, stop_adj, cap);
        let both = emit(b).band(ge_1, in_cap);
        all_ok = emit(b).band(all_ok, both);
    }
    all_ok
}

fn push_hoisted_ptr_vars(fs: &mut FuncState, b: &mut FunctionBuilder<'_>, ptrs: &[(LocalId, u16)]) {
    for &(al, kind) in ptrs {
        if fs.hoisted_arr_ptrs.iter().any(|&(a, ..)| a == al) {
            continue;
        }
        let arr_val = load_local_val(fs, b, al).val;
        let ptr = make_arr_base(b, arr_val);
        let cap = emit(b).load(I64, MemFlagsData::trusted(), ptr, ARR_CAP_OFF as i32);
        let data = emit(b).load(I64, MemFlagsData::trusted(), ptr, ARR_DATA_OFF as i32);
        let data_var = b.declare_var(I64);
        let cap_var = b.declare_var(I64);
        b.def_var(data_var, data);
        b.def_var(cap_var, cap);
        fs.hoisted_arr_ptrs.push((al, kind, data_var, cap_var));
    }
}

pub(super) fn refresh_hoisted_arr_ptrs(fs: &FuncState, b: &mut FunctionBuilder<'_>) {
    for &(al, _, data_var, cap_var) in &fs.hoisted_arr_ptrs {
        let arr_val = load_local_val(fs, b, al).val;
        let ptr = make_arr_base(b, arr_val);
        let cap = emit(b).load(I64, MemFlagsData::trusted(), ptr, ARR_CAP_OFF as i32);
        let data = emit(b).load(I64, MemFlagsData::trusted(), ptr, ARR_DATA_OFF as i32);
        b.def_var(data_var, data);
        b.def_var(cap_var, cap);
    }
}

fn emit_for_num_i64_inner(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    var: LocalId,
    start: ir::Value,
    stop: ir::Value,
    step: ir::Value,
    static_step: Option<i64>,
    body: &IrBlock,
) {
    let idx_var = b.declare_var(I64);
    b.def_var(idx_var, start);
    let (hdr, body_blk, latch, exit) = create_for_blocks(b);
    emit(b).jump(hdr, &[]);
    b.switch_to_block(hdr);
    let cur = b.use_var(idx_var);
    let cond = for_cmp_i64(b, cur, stop, step, static_step);
    emit(b).brif(cond, body_blk, &[], exit, &[]);
    emit_for_body_and_latch(
        ctx, fs, b, fidx, var,
        ExprVal { val: cur, repr: Repr::I64, ty: ValType::Int },
        body, (body_blk, latch, exit),
    );
    let cur_idx = b.use_var(idx_var);
    let next = emit(b).iadd(cur_idx, step);
    b.def_var(idx_var, next);
    finish_for_loop(b, hdr, exit);
}

#[derive(Default)]
struct HoistPlan {
    exact: Vec<(LocalId, u16, i64)>,
    ptrs: Vec<(LocalId, u16)>,
}

fn collect_hoistable_arrs(
    ctx: &CodegenCtx<'_>,
    fidx: usize,
    var: LocalId,
    body: &IrBlock,
) -> HoistPlan {
    if body.stmts.len() > MAX_HOIST_BODY_STMTS
        || super::budget::block_has_calls(body)
        || block_has_heap_alloc(ctx, fidx, body)
    {
        return HoistPlan::default();
    }
    let mut plan = HoistPlan::default();
    let mut reassigned = vec![false; ctx.prog.funcs[fidx].num_locals];
    scan_hoist_block(ctx, fidx, var, body, &mut plan, &mut reassigned);
    if reassigned[var.0 as usize] {
        return HoistPlan::default();
    }
    let caps = &ctx.prog.funcs[fidx].local_captures;
    plan.exact.retain(|(al, _, _)| !reassigned[al.0 as usize] && caps[al.0 as usize] != CaptureKind::MutableBox);
    plan.ptrs.retain(|(al, _)| !reassigned[al.0 as usize] && caps[al.0 as usize] != CaptureKind::MutableBox);
    plan
}

fn is_non_alloc_field_write(ctx: &CodegenCtx<'_>, fidx: usize, table: &IrExpr, key: StrId) -> bool {
    let IrExpr::Local(l) = table else {
        return false;
    };
    match ctx.facts.local_types[fidx][l.0 as usize] {
        ValType::Struct(sid, false) => ctx.facts.find_struct_field(sid, key).is_some(),
        ValType::SizedArr(sk, false, _) => sk == key,
        _ => false,
    }
}

fn block_has_heap_alloc(ctx: &CodegenCtx<'_>, fidx: usize, b: &IrBlock) -> bool {
    b.stmts.iter().any(|s| match s {
        IrStmt::Do(ib) | IrStmt::While { body: ib, .. } | IrStmt::Repeat { body: ib, .. } | IrStmt::ForNum { body: ib, .. } => {
            block_has_heap_alloc(ctx, fidx, ib)
        }
        IrStmt::ForIn { .. } | IrStmt::Call(_) => true,
        IrStmt::If { branches, else_block } => {
            branches.iter().any(|(c, ib)| expr_has_heap_alloc(ctx, c) || block_has_heap_alloc(ctx, fidx, ib))
                || else_block.as_ref().is_some_and(|ib| block_has_heap_alloc(ctx, fidx, ib))
        }
        IrStmt::Assign { targets, values } => {
            targets.iter().any(|lv| match lv {
                IrLValue::Field { table, key } => {
                    expr_has_heap_alloc(ctx, table) || !is_non_alloc_field_write(ctx, fidx, table, *key)
                }
                IrLValue::Index { table, key } => expr_has_heap_alloc(ctx, table) || expr_has_heap_alloc(ctx, key),
                _ => false,
            }) || values.iter().any(|e| expr_has_heap_alloc(ctx, e))
        }
        IrStmt::Local { values, .. } | IrStmt::Return(values) => {
            values.iter().any(|e| expr_has_heap_alloc(ctx, e))
        }
        IrStmt::Break => false,
    })
}

fn expr_has_heap_alloc(ctx: &CodegenCtx<'_>, e: &IrExpr) -> bool {
    match e {
        IrExpr::Table { .. } | IrExpr::BuiltinLib(_) | IrExpr::Call(_) => true,
        IrExpr::Closure(fid) => !ctx.prog.funcs[fid.0 as usize].upvals.is_empty(),
        IrExpr::Binary { op: BinOp::Concat, .. } => true,
        IrExpr::Field { .. } | IrExpr::Index { .. } if ctx.facts.has_fn_index_metamethod => true,
        IrExpr::Field { table, .. } | IrExpr::Unary { expr: table, .. } => expr_has_heap_alloc(ctx, table),
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            expr_has_heap_alloc(ctx, left) || expr_has_heap_alloc(ctx, right)
        }
        _ => false,
    }
}

fn scan_hoist_block(
    ctx: &CodegenCtx<'_>,
    fidx: usize,
    var: LocalId,
    b: &IrBlock,
    plan: &mut HoistPlan,
    reassigned: &mut [bool],
) {
    for s in &b.stmts {
        match s {
            IrStmt::Do(ib) => scan_hoist_block(ctx, fidx, var, ib, plan, reassigned),
            IrStmt::While { cond, body: ib } | IrStmt::Repeat { body: ib, cond } => {
                scan_hoist_expr(ctx, fidx, var, cond, plan);
                scan_hoist_block(ctx, fidx, var, ib, plan, reassigned);
            }
            IrStmt::ForNum { var: iv, start, stop, step, body: ib } => {
                reassigned[iv.0 as usize] = true;
                scan_hoist_expr(ctx, fidx, var, start, plan);
                scan_hoist_expr(ctx, fidx, var, stop, plan);
                if let Some(st) = step {
                    scan_hoist_expr(ctx, fidx, var, st, plan);
                }
                scan_hoist_block(ctx, fidx, var, ib, plan, reassigned);
            }
            IrStmt::If { branches, else_block } => {
                for (c, ib) in branches {
                    scan_hoist_expr(ctx, fidx, var, c, plan);
                    scan_hoist_block(ctx, fidx, var, ib, plan, reassigned);
                }
                if let Some(eb) = else_block {
                    scan_hoist_block(ctx, fidx, var, eb, plan, reassigned);
                }
            }
            IrStmt::Local { locals, values } => {
                locals.iter().for_each(|l| reassigned[l.0 as usize] = true);
                values.iter().for_each(|e| scan_hoist_expr(ctx, fidx, var, e, plan));
            }
            IrStmt::Assign { targets, values } => {
                for lv in targets {
                    scan_hoist_lval(ctx, fidx, var, lv, plan, reassigned);
                }
                values.iter().for_each(|e| scan_hoist_expr(ctx, fidx, var, e, plan));
            }
            IrStmt::Return(values) => values.iter().for_each(|e| scan_hoist_expr(ctx, fidx, var, e, plan)),
            _ => {}
        }
    }
}

fn scan_hoist_lval(
    ctx: &CodegenCtx<'_>,
    fidx: usize,
    var: LocalId,
    lv: &IrLValue,
    plan: &mut HoistPlan,
    reassigned: &mut [bool],
) {
    match lv {
        IrLValue::Local(l) => reassigned[l.0 as usize] = true,
        IrLValue::Field { table, .. } => scan_hoist_expr(ctx, fidx, var, table, plan),
        IrLValue::Index { table, key } => {
            if let IrExpr::Local(al) = table
                && let ValType::Arr(k, false, false, _) = ctx.facts.local_types[fidx][al.0 as usize]
            {
                add_ptr_cand(&mut plan.ptrs, *al, k);
                if let Some((kl, off)) = match_hoisted_idx_key(key)
                    && kl == var
                {
                    add_exact_cand(&mut plan.exact, *al, k, off);
                } else {
                    scan_hoist_expr(ctx, fidx, var, key, plan);
                }
            } else {
                scan_hoist_expr(ctx, fidx, var, table, plan);
                scan_hoist_expr(ctx, fidx, var, key, plan);
            }
        }
        _ => {}
    }
}

fn scan_hoist_expr(
    ctx: &CodegenCtx<'_>,
    fidx: usize,
    var: LocalId,
    e: &IrExpr,
    plan: &mut HoistPlan,
) {
    match e {
        IrExpr::Index { table, key } => {
            if let IrExpr::Local(al) = &**table
                && let ValType::Arr(k, false, false, _) = ctx.facts.local_types[fidx][al.0 as usize]
            {
                add_ptr_cand(&mut plan.ptrs, *al, k);
                if let Some((kl, off)) = match_hoisted_idx_key(key)
                    && kl == var
                {
                    add_exact_cand(&mut plan.exact, *al, k, off);
                } else {
                    scan_hoist_expr(ctx, fidx, var, key, plan);
                }
            } else {
                scan_hoist_expr(ctx, fidx, var, table, plan);
                scan_hoist_expr(ctx, fidx, var, key, plan);
            }
        }
        IrExpr::Binary { left: table, right: key, .. } => {
            scan_hoist_expr(ctx, fidx, var, table, plan);
            scan_hoist_expr(ctx, fidx, var, key, plan);
        }
        IrExpr::Field { table, .. } | IrExpr::Unary { expr: table, .. } => {
            scan_hoist_expr(ctx, fidx, var, table, plan);
        }
        _ => {}
    }
}

fn add_ptr_cand(ptrs: &mut Vec<(LocalId, u16)>, al: LocalId, kind: u16) {
    if !ptrs.iter().any(|&(a, _)| a == al) {
        ptrs.push((al, kind));
    }
}

fn add_exact_cand(exact: &mut Vec<(LocalId, u16, i64)>, al: LocalId, kind: u16, off: i64) {
    if !exact.iter().any(|&(a, _, o)| a == al && o == off) {
        exact.push((al, kind, off));
    }
}

fn create_for_blocks(b: &mut FunctionBuilder<'_>) -> (ir::Block, ir::Block, ir::Block, ir::Block) {
    (b.create_block(), b.create_block(), b.create_block(), b.create_block())
}

fn emit_for_body_and_latch(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    var: LocalId,
    cur_ev: ExprVal,
    body: &IrBlock,
    (body_blk, latch, exit): (ir::Block, ir::Block, ir::Block),
) {
    b.switch_to_block(body_blk);
    b.seal_block(body_blk);
    store_local_val(fs, b, var, cur_ev);
    let saved_nn = fs.proven_non_nil.len();
    fs.loop_exits.push(exit);
    let term = emit_block(ctx, fs, b, fidx, body);
    fs.loop_exits.pop();
    fs.proven_non_nil.truncate(saved_nn);
    if !term {
        emit(b).jump(latch, &[]);
    }
    b.switch_to_block(latch);
    b.seal_block(latch);
}

fn finish_for_loop(b: &mut FunctionBuilder<'_>, hdr: ir::Block, exit: ir::Block) {
    emit(b).jump(hdr, &[]);
    b.seal_block(hdr);
    b.switch_to_block(exit);
    b.seal_block(exit);
}

fn for_cmp_i64(
    b: &mut FunctionBuilder<'_>,
    cur: ir::Value,
    stop: ir::Value,
    step: ir::Value,
    static_step: Option<i64>,
) -> ir::Value {
    match static_step {
        Some(k) if k >= 0 => emit(b).icmp(IntCC::SignedLessThanOrEqual, cur, stop),
        Some(_) => emit(b).icmp(IntCC::SignedGreaterThanOrEqual, cur, stop),
        None => {
            let pos = emit(b).icmp_imm_s(IntCC::SignedGreaterThanOrEqual, step, 0);
            let le = emit(b).icmp(IntCC::SignedLessThanOrEqual, cur, stop);
            let ge = emit(b).icmp(IntCC::SignedGreaterThanOrEqual, cur, stop);
            emit(b).select(pos, le, ge)
        }
    }
}

fn emit_for_num_float(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    var: LocalId,
    start_ev: ExprVal,
    stop_ev: ExprVal,
    step_ev: ExprVal,
    body: &IrBlock,
) {
    let start = val_to_f64(ctx, b, start_ev);
    let stop = val_to_f64(ctx, b, stop_ev);
    let step = val_to_f64(ctx, b, step_ev);
    let fvar = b.declare_var(F64);
    b.def_var(fvar, start);
    let (hdr, body_blk, latch, exit) = create_for_blocks(b);
    emit(b).jump(hdr, &[]);
    b.switch_to_block(hdr);
    let cur = b.use_var(fvar);
    let cond = for_cmp_f64(b, cur, stop, step);
    emit(b).brif(cond, body_blk, &[], exit, &[]);
    emit_for_body_and_latch(
        ctx, fs, b, fidx, var,
        ExprVal { val: cur, repr: Repr::F64, ty: ValType::Float },
        body, (body_blk, latch, exit),
    );
    let cur_f = b.use_var(fvar);
    let next = emit(b).fadd(cur_f, step);
    b.def_var(fvar, next);
    finish_for_loop(b, hdr, exit);
}

fn for_cmp_f64(b: &mut FunctionBuilder<'_>, cur: ir::Value, stop: ir::Value, step: ir::Value) -> ir::Value {
    let zero = emit(b).f64const(0.0);
    let pos = emit(b).fcmp(FloatCC::GreaterThanOrEqual, step, zero);
    let le = emit(b).fcmp(FloatCC::LessThanOrEqual, cur, stop);
    let ge = emit(b).fcmp(FloatCC::GreaterThanOrEqual, cur, stop);
    emit(b).select(pos, le, ge)
}

pub(super) fn emit_for_in(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    vars: &[LocalId],
    iters: &[IrExpr],
    body: &IrBlock,
) {
    let init = eval_rhs_list(ctx, fs, b, fidx, iters, FOR_IN_STATE_COUNT);
    let ctrl_var = b.declare_var(I64);
    b.def_var(ctrl_var, init[FOR_IN_CALL_ARGS].val);
    let args_stack = b.create_sized_stack_slot(StackSlotData::new(
        StackSlotKind::ExplicitSlot,
        (FOR_IN_CALL_ARGS * PTR_ALIGN) as u32,
        STACK_ALIGN_SHIFT,
    ));
    emit_for_in_loop(ctx, fs, b, fidx, vars, body, (init[0].val, init[1].val, ctrl_var), args_stack);
}

fn emit_for_in_loop(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    vars: &[LocalId],
    body: &IrBlock,
    (iter_fn, state_v, ctrl_var): (ir::Value, ir::Value, Variable),
    args_stack: ir::StackSlot,
) {
    let hdr = b.create_block();
    let body_blk = b.create_block();
    let exit = b.create_block();
    emit(b).jump(hdr, &[]);
    b.switch_to_block(hdr);
    let ret0 = call_for_in_step(ctx, b, iter_fn, state_v, ctrl_var, args_stack);
    let is_nil = emit(b).icmp_imm_s(IntCC::Equal, ret0, VAL_NIL as i64);
    emit(b).brif(is_nil, exit, &[], body_blk, &[]);
    b.switch_to_block(body_blk);
    b.seal_block(body_blk);
    store_local_val(fs, b, vars[0], ExprVal { val: ret0, repr: Repr::Val, ty: ValType::Any });
    b.def_var(ctrl_var, ret0);
    bind_extra_for_in_vars(ctx, fs, b, vars);
    let saved_nn = fs.proven_non_nil.len();
    fs.loop_exits.push(exit);
    let term = emit_block(ctx, fs, b, fidx, body);
    fs.loop_exits.pop();
    fs.proven_non_nil.truncate(saved_nn);
    if !term {
        emit(b).jump(hdr, &[]);
    }
    b.seal_block(hdr);
    b.switch_to_block(exit);
    b.seal_block(exit);
}

fn call_for_in_step(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    iter_fn: ir::Value,
    state_v: ir::Value,
    ctrl_var: Variable,
    args_stack: ir::StackSlot,
) -> ir::Value {
    let ctrl_v = b.use_var(ctrl_var);
    emit(b).stack_store(I64, state_v, args_stack, 0);
    emit(b).stack_store(I64, ctrl_v, args_stack, PTR_ALIGN as i32);
    let args_addr = emit(b).stack_addr(I64, args_stack, 0);
    super::func::store_extra_ret_count(ctx, b, 1);
    let nargs_v = emit(b).iconst(I64, FOR_IN_CALL_ARGS as i64);
    let fref = ctx.module.declare_func_in_func(ctx.rt.call, b.func);
    let inst = emit(b).call(fref, &[iter_fn, nargs_v, args_addr]);
    b.inst_results(inst)[0]
}

fn bind_extra_for_in_vars(
    ctx: &mut CodegenCtx<'_>,
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    vars: &[LocalId],
) {
    if vars.len() <= 1 {
        return;
    }
    let gv_cnt = ctx.module.declare_data_in_func(ctx.rt.extra_ret_count, b.func);
    let cnt_addr = emit(b).symbol_value(I64, gv_cnt);
    let gv_rets = ctx.module.declare_data_in_func(ctx.rt.extra_rets, b.func);
    let rets_ptr = emit(b).symbol_value(I64, gv_rets);
    let cnt = emit(b).load(I64, MemFlagsData::trusted(), cnt_addr, 0);
    for (idx, lid) in vars.iter().enumerate().skip(1) {
        let v = load_extra_ret(b, cnt, rets_ptr, idx);
        store_local_val(fs, b, *lid, ExprVal { val: v, repr: Repr::Val, ty: ValType::Any });
    }
}
