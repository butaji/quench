//! Direct, PIC-dispatched method, builtin-fastpath, and dynamic closure calls.

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::types::I64;
use cranelift_codegen::ir::{self, InstBuilder, MemFlagsData, StackSlotData, StackSlotKind};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::Module;

use crate::abi::{CLOSURE_FN_OFF, PTR_ALIGN, STRUCT_META_OFF, TAG_FN, TAG_OBJ, TAG_TBL, TBL_META_OFF, VAL_NIL};
use crate::hir::*;
use crate::types::ValType;

use super::expr::{emit_expr, load_root_or};
use super::func::{
    clif_ty_for_repr, convert_repr, direct_has_env, direct_param_repr, direct_ret_repr,
    make_arr_base, push_temp_root, store_extra_ret_count, tag_of_ir, to_val, ExprVal, FuncState,
    Repr,
};
use super::{emit, uniform_lua_sig, CodegenCtx, STACK_ALIGN_SHIFT};

pub(super) fn emit_call(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    call: &IrCall,
    multi_ret: bool,
) -> ExprVal {
    if let Some(ev) = super::call_inline::try_emit_builtin_fast(ctx, fs, b, fidx, call, multi_ret) {
        if multi_ret {
            store_extra_ret_count(ctx, b, 1);
        }
        return ev;
    }
    if call.method.is_none()
        && let Some(fid) = resolve_direct_func(ctx, fidx, &call.callee)
    {
        return emit_direct_call(ctx, fs, b, fidx, &call.callee, fid, &call.args, multi_ret);
    }
    if call.method.is_some() {
        return emit_method_call(ctx, fs, b, fidx, call, multi_ret);
    }
    if call.method.is_none()
        && let IrExpr::Field { table, key } = &*call.callee
    {
        if let Some(fid) = ctx.facts.call_mono_target[call.id as usize] {
            return emit_field_mono_call(ctx, fs, b, fidx, call, fid, multi_ret);
        }
        if ctx.facts.immutable_methods[key.0 as usize] != 0
            && let Some(pic_slot) = ctx.alloc_pic_slot()
        {
            return super::call_fast::emit_field_pic(ctx, fs, b, fidx, table, *key, &call.args, pic_slot, multi_ret);
        }
    }
    emit_dynamic_call(ctx, fs, b, fidx, call.id, &call.callee, &call.args, multi_ret)
}

fn emit_field_mono_call(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    call: &IrCall,
    fid: FuncId,
    multi_ret: bool,
) -> ExprVal {
    let IrExpr::Field { table, key } = &*call.callee else {
        unreachable!();
    };
    let fi = fid.0 as usize;
    if ctx.facts.call_direct_no_pic[call.id as usize] && !direct_has_env(ctx.prog, fi) {
        if !is_pure_recv_expr(table) {
            let _ = emit_expr(ctx, fs, b, fidx, table);
        }
        return emit_direct_call(ctx, fs, b, fidx, &IrExpr::Closure(fid), fid, &call.args, multi_ret);
    }
    if let Some(pic_slot) = ctx.alloc_pic_slot() {
        return super::call_fast::emit_field_pic_mono(ctx, fs, b, fidx, table, *key, fid, &call.args, pic_slot, multi_ret);
    }
    emit_dynamic_call(ctx, fs, b, fidx, call.id, &call.callee, &call.args, multi_ret)
}

fn is_pure_recv_expr(expr: &IrExpr) -> bool {
    matches!(expr, IrExpr::Local(_) | IrExpr::Upval(..) | IrExpr::Global(_) | IrExpr::BuiltinLib(_))
}

fn resolve_direct_func(ctx: &CodegenCtx<'_>, fidx: usize, callee: &IrExpr) -> Option<FuncId> {
    match callee {
        IrExpr::Closure(fid) => Some(*fid),
        IrExpr::Local(lid) => match ctx.facts.local_types[fidx][lid.0 as usize] {
            ValType::Fn(Some(fid)) => Some(fid),
            _ => None,
        },
        IrExpr::Global(gid) => match ctx.facts.global_types[gid.0 as usize] {
            ValType::Fn(Some(fid)) => Some(fid),
            _ => None,
        },
        IrExpr::Upval(uid, _) => match crate::resolve_clean::resolve_upval_root(ctx.prog, fidx, *uid)
            .map(|(rf, rl)| ctx.facts.local_types[rf][rl])
        {
            Some(ValType::Fn(Some(fid))) => Some(fid),
            _ => None,
        },
        _ => None,
    }
}

fn emit_direct_call(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    callee: &IrExpr,
    callee_fid: FuncId,
    args: &[IrExpr],
    multi_ret: bool,
) -> ExprVal {
    let saved = fs.temp_cursor;
    let fi = callee_fid.0 as usize;
    let env_slot = if direct_has_env(ctx.prog, fi) {
        let c_ev = emit_expr(ctx, fs, b, fidx, callee);
        let c_raw = to_val(b, c_ev);
        let c_slot = push_temp_root(fs, b, c_raw);
        Some((c_raw, c_slot))
    } else {
        None
    };
    let evaluated = eval_args_preserving_repr(ctx, fs, b, fidx, args);
    let num_params = ctx.prog.funcs[fi].params.len();
    let mut call_args = Vec::with_capacity(num_params + usize::from(env_slot.is_some()));
    if let Some((c_raw, c_slot)) = env_slot {
        call_args.push(load_root_or(fs, b, c_slot, c_raw));
    }
    for (pidx, (ev, slot)) in evaluated.iter().take(num_params).enumerate() {
        let cur_v = load_root_or(fs, b, *slot, ev.val);
        let want = direct_param_repr(ctx.prog, ctx.facts, fi, pidx);
        call_args.push(convert_repr(b, ExprVal { val: cur_v, ..*ev }, want));
    }
    for pidx in evaluated.len()..num_params {
        let want = direct_param_repr(ctx.prog, ctx.facts, fi, pidx);
        let nil_ev = ExprVal { val: emit(b).iconst(I64, VAL_NIL as i64), repr: Repr::Val, ty: ValType::Nil };
        call_args.push(convert_repr(b, nil_ev, want));
    }
    if multi_ret {
        store_extra_ret_count(ctx, b, 1);
    }
    let direct_id = ctx.func_decls[fi].direct_id.expect("reachable direct fn");
    let fref = ctx.module.declare_func_in_func(direct_id, b.func);
    let call_inst = emit(b).call(fref, &call_args);
    let res = b.inst_results(call_inst)[0];
    fs.restore_temp_roots(b, saved);
    ExprVal { val: res, repr: direct_ret_repr(ctx.facts, fi), ty: ctx.facts.func_returns[fi] }
}

pub(super) fn eval_args_preserving_repr(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    args: &[IrExpr],
) -> Vec<(ExprVal, Option<usize>)> {
    let mut out = Vec::with_capacity(args.len());
    for a in args {
        let ev = emit_expr(ctx, fs, b, fidx, a);
        let slot = (ev.repr == Repr::Val).then(|| push_temp_root(fs, b, ev.val)).flatten();
        out.push((ev, slot));
    }
    out
}

pub(super) fn method_direct_ret_repr(ctx: &CodegenCtx<'_>, key: StrId) -> (Repr, ValType) {
    let target = ctx.facts.single_method_target[key.0 as usize];
    let res_ty = target.map_or(ValType::Any, |fid| ctx.facts.func_returns[fid.0 as usize]);
    let ret_repr = target.map_or(Repr::Val, |fid| direct_ret_repr(ctx.facts, fid.0 as usize));
    (ret_repr, res_ty)
}

fn emit_method_call(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    call: &IrCall,
    multi_ret: bool,
) -> ExprVal {
    let method = call.method.expect("method name");
    let immutable = ctx.facts.immutable_methods[method.0 as usize] != 0;
    let mono_direct = ctx.facts.call_mono_target[call.id as usize]
        .or_else(|| if immutable { ctx.facts.single_method_target[method.0 as usize] } else { None });
    if let Some(fid) = mono_direct {
        return emit_mono_method_call(ctx, fs, b, fidx, call, fid, multi_ret);
    }
    let saved = fs.temp_cursor;
    let r_ev = emit_expr(ctx, fs, b, fidx, &call.callee);
    let r_raw = to_val(b, r_ev);
    let r_slot = push_temp_root(fs, b, r_raw);
    let rooted_args = eval_and_root_args(ctx, fs, b, fidx, &call.args);
    let mut all_slots = Vec::with_capacity(1 + rooted_args.len());
    all_slots.push((r_raw, r_slot));
    all_slots.extend_from_slice(&rooted_args);
    let res_ty = ctx.facts.call_ret_types[call.id as usize];
    let ev = if immutable && let Some(pic_slot) = ctx.alloc_pic_slot() {
        let res = emit_method_pic(ctx, fs, b, r_ev.ty, method, pic_slot, &all_slots, multi_ret, (Repr::Val, res_ty));
        ExprVal { val: res, repr: Repr::Val, ty: res_ty }
    } else {
        let res = emit_method_slow(ctx, fs, b, method, &all_slots, multi_ret);
        ExprVal { val: res, repr: Repr::Val, ty: res_ty }
    };
    fs.restore_temp_roots(b, saved);
    ev
}

fn emit_mono_method_call(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    call: &IrCall,
    fid: FuncId,
    multi_ret: bool,
) -> ExprVal {
    let saved = fs.temp_cursor;
    let fi = fid.0 as usize;
    let ret_repr = direct_ret_repr(ctx.facts, fi);
    let res_ty = ctx.facts.func_returns[fi];
    let r_ev = emit_expr(ctx, fs, b, fidx, &call.callee);
    let r_raw = to_val(b, r_ev);
    let r_slot = push_temp_root(fs, b, r_raw);
    let eval_args = eval_args_preserving_repr(ctx, fs, b, fidx, &call.args);
    let mut all_evs = Vec::with_capacity(1 + eval_args.len());
    all_evs.push((ExprVal { val: r_raw, repr: Repr::Val, ty: r_ev.ty }, r_slot));
    all_evs.extend_from_slice(&eval_args);
    let method = call.method.expect("method name");
    let res = if ctx.facts.call_direct_no_pic[call.id as usize] && !direct_has_env(ctx.prog, fi) {
        if multi_ret {
            store_extra_ret_count(ctx, b, 1);
        }
        emit_direct_callee_evs(ctx, fs, b, fid, None, &all_evs)
    } else if ctx.facts.call_all_sites_mono[call.id as usize]
        && !direct_has_env(ctx.prog, fi)
        && matches!(r_ev.ty, ValType::Struct(_, true))
    {
        let table_lid = match &*call.callee {
            IrExpr::Local(l) => Some(*l),
            _ => None,
        };
        let r_cur = load_root_or(fs, b, r_slot, r_raw);
        super::structs::emit_struct_non_nil_guard(ctx, fs, b, fidx, r_cur, true, table_lid);
        if multi_ret {
            store_extra_ret_count(ctx, b, 1);
        }
        emit_direct_callee_evs(ctx, fs, b, fid, None, &all_evs)
    } else if let Some(pic_slot) = ctx.alloc_pic_slot() {
        emit_method_pic_ev(ctx, fs, b, r_ev.ty, method, fid, pic_slot, &all_evs, multi_ret, (ret_repr, res_ty))
    } else {
        let all_slots = box_evs_to_slots(fs, b, &all_evs);
        let slow = emit_method_slow(ctx, fs, b, method, &all_slots, multi_ret);
        convert_repr(b, ExprVal { val: slow, repr: Repr::Val, ty: res_ty }, ret_repr)
    };
    fs.restore_temp_roots(b, saved);
    ExprVal { val: res, repr: ret_repr, ty: res_ty }
}

pub(super) fn emit_method_slow(
    ctx: &mut CodegenCtx<'_>,
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    method: StrId,
    all_slots: &[(ir::Value, Option<usize>)],
    multi_ret: bool,
) -> ir::Value {
    let recv_cur = load_root_or(fs, b, all_slots[0].1, all_slots[0].0);
    let key_v = ctx.str_val_expr(b, method);
    let get_ref = ctx.module.declare_func_in_func(ctx.rt.tbl_get, b.func);
    let call_inst = emit(b).call(get_ref, &[recv_cur, key_v]);
    let callee_v = b.inst_results(call_inst)[0];
    invoke_rooted_rt_call(ctx, fs, b, callee_v, None, all_slots, multi_ret)
}

fn emit_method_pic_ev(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    recv_ty: ValType,
    method: StrId,
    fid: FuncId,
    pic_slot: usize,
    all_evs: &[(ExprVal, Option<usize>)],
    multi_ret: bool,
    (ret_repr, res_ty): (Repr, ValType),
) -> ir::Value {
    let recv_v = load_root_or(fs, b, all_evs[0].1, all_evs[0].0.val);
    let (chk_meta, hit_blk, miss_blk, merge) = (b.create_block(), b.create_block(), b.create_block(), b.create_block());
    b.append_block_param(merge, clif_ty_for_repr(ret_repr));
    branch_on_recv_tag(b, recv_v, recv_ty, chk_meta, miss_blk);
    emit_pic_meta_check(ctx, b, recv_v, recv_ty, pic_slot, chk_meta, hit_blk, miss_blk);
    b.switch_to_block(hit_blk);
    b.seal_block(hit_blk);
    if multi_ret {
        store_extra_ret_count(ctx, b, 1);
    }
    let hit_res = emit_pic_direct_hit_ev(ctx, fs, b, fid, pic_slot, all_evs);
    emit(b).jump(merge, &[hit_res.into()]);
    b.switch_to_block(miss_blk);
    b.seal_block(miss_blk);
    let all_slots = box_evs_to_slots(fs, b, all_evs);
    let miss_raw = emit_pic_miss(ctx, fs, b, method, pic_slot, &all_slots, multi_ret);
    let miss_conv = convert_repr(b, ExprVal { val: miss_raw, repr: Repr::Val, ty: res_ty }, ret_repr);
    emit(b).jump(merge, &[miss_conv.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    b.block_params(merge)[0]
}

pub(super) fn box_evs_to_slots(
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    all_evs: &[(ExprVal, Option<usize>)],
) -> Vec<(ir::Value, Option<usize>)> {
    all_evs
        .iter()
        .map(|&(ev, slot)| {
            let cur = load_root_or(fs, b, slot, ev.val);
            let val = to_val(b, ExprVal { val: cur, ..ev });
            (val, slot)
        })
        .collect()
}

fn branch_on_recv_tag(
    b: &mut FunctionBuilder<'_>,
    recv_v: ir::Value,
    recv_ty: ValType,
    chk_meta: ir::Block,
    miss_blk: ir::Block,
) {
    match recv_ty {
        ValType::Struct(_, false) => {
            emit(b).jump(chk_meta, &[]);
        }
        ValType::Struct(_, true) => {
            let tag = tag_of_ir(b, recv_v);
            let is_obj = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_OBJ as i64);
            emit(b).brif(is_obj, chk_meta, &[], miss_blk, &[]);
        }
        _ => {
            let tag = tag_of_ir(b, recv_v);
            let is_tbl = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_TBL as i64);
            let is_obj = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_OBJ as i64);
            let valid_t = emit(b).bor(is_tbl, is_obj);
            emit(b).brif(valid_t, chk_meta, &[], miss_blk, &[]);
        }
    }
}

fn emit_method_pic(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    recv_ty: ValType,
    method: StrId,
    pic_slot: usize,
    all_slots: &[(ir::Value, Option<usize>)],
    multi_ret: bool,
    (ret_repr, res_ty): (Repr, ValType),
) -> ir::Value {
    let recv_v = load_root_or(fs, b, all_slots[0].1, all_slots[0].0);
    let (chk_meta, hit_blk, miss_blk, merge) = (b.create_block(), b.create_block(), b.create_block(), b.create_block());
    b.append_block_param(merge, clif_ty_for_repr(ret_repr));
    branch_on_recv_tag(b, recv_v, recv_ty, chk_meta, miss_blk);
    emit_pic_meta_check(ctx, b, recv_v, recv_ty, pic_slot, chk_meta, hit_blk, miss_blk);
    emit_pic_hit(ctx, fs, b, method, pic_slot, all_slots, multi_ret, hit_blk, merge);
    b.switch_to_block(miss_blk);
    b.seal_block(miss_blk);
    let miss_raw = emit_pic_miss(ctx, fs, b, method, pic_slot, all_slots, multi_ret);
    let miss_conv = convert_repr(b, ExprVal { val: miss_raw, repr: Repr::Val, ty: res_ty }, ret_repr);
    emit(b).jump(merge, &[miss_conv.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    b.block_params(merge)[0]
}

fn emit_pic_meta_check(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    recv_v: ir::Value,
    recv_ty: ValType,
    pic_slot: usize,
    chk_meta: ir::Block,
    hit_blk: ir::Block,
    miss_blk: ir::Block,
) {
    b.switch_to_block(chk_meta);
    b.seal_block(chk_meta);
    let ptr = make_arr_base(b, recv_v);
    let meta = if matches!(recv_ty, ValType::Struct(..)) {
        emit(b).load(I64, MemFlagsData::trusted(), ptr, STRUCT_META_OFF as i32)
    } else {
        let tag = tag_of_ir(b, recv_v);
        let is_obj = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_OBJ as i64);
        let tbl_m = emit(b).iconst(I64, TBL_META_OFF as i64);
        let obj_m = emit(b).iconst(I64, STRUCT_META_OFF as i64);
        let off = emit(b).select(is_obj, obj_m, tbl_m);
        let maddr = emit(b).iadd(ptr, off);
        emit(b).load(I64, MemFlagsData::trusted(), maddr, 0)
    };
    let gv = ctx.module.declare_data_in_func(ctx.globals_data, b.func);
    let gbase = emit(b).symbol_value(I64, gv);
    let pic_meta = emit(b).load(I64, MemFlagsData::trusted(), gbase, (pic_slot * PTR_ALIGN) as i32);
    let pic_self = emit(b).load(I64, MemFlagsData::trusted(), gbase, ((pic_slot + 2) * PTR_ALIGN) as i32);
    let valid_meta = emit(b).icmp_imm_s(IntCC::NotEqual, meta, VAL_NIL as i64);
    let same_meta = emit(b).icmp(IntCC::Equal, meta, pic_meta);
    let meta_hit = emit(b).band(valid_meta, same_meta);
    let self_hit = emit(b).icmp(IntCC::Equal, recv_v, pic_self);
    let hit = emit(b).bor(meta_hit, self_hit);
    emit(b).brif(hit, hit_blk, &[], miss_blk, &[]);
}

fn emit_pic_hit(
    ctx: &mut CodegenCtx<'_>,
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    method: StrId,
    pic_slot: usize,
    all_slots: &[(ir::Value, Option<usize>)],
    multi_ret: bool,
    hit_blk: ir::Block,
    merge: ir::Block,
) {
    b.switch_to_block(hit_blk);
    b.seal_block(hit_blk);
    if multi_ret {
        store_extra_ret_count(ctx, b, 1);
    }
    if let Some(fid) = ctx.facts.single_method_target[method.0 as usize] {
        let res = emit_pic_direct_hit(ctx, fs, b, fid, pic_slot, all_slots);
        emit(b).jump(merge, &[res.into()]);
        return;
    }
    let gv = ctx.module.declare_data_in_func(ctx.globals_data, b.func);
    let gbase = emit(b).symbol_value(I64, gv);
    let pic_fn = emit(b).load(I64, MemFlagsData::trusted(), gbase, ((pic_slot + 1) * PTR_ALIGN) as i32);
    let res = emit_indirect_closure_call(ctx, fs, b, pic_fn, all_slots);
    emit(b).jump(merge, &[res.into()]);
}

fn load_pic_fn(ctx: &mut CodegenCtx<'_>, b: &mut FunctionBuilder<'_>, pic_slot: usize) -> ir::Value {
    let gv = ctx.module.declare_data_in_func(ctx.globals_data, b.func);
    let gbase = emit(b).symbol_value(I64, gv);
    emit(b).load(I64, MemFlagsData::trusted(), gbase, ((pic_slot + 1) * PTR_ALIGN) as i32)
}

pub(super) fn emit_pic_direct_hit_ev(
    ctx: &mut CodegenCtx<'_>,
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    fid: FuncId,
    pic_slot: usize,
    all_evs: &[(ExprVal, Option<usize>)],
) -> ir::Value {
    let fi = fid.0 as usize;
    let env_v = direct_has_env(ctx.prog, fi).then(|| load_pic_fn(ctx, b, pic_slot));
    emit_direct_callee_evs(ctx, fs, b, fid, env_v, all_evs)
}

fn emit_direct_callee_evs(
    ctx: &mut CodegenCtx<'_>,
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    fid: FuncId,
    env_v: Option<ir::Value>,
    all_evs: &[(ExprVal, Option<usize>)],
) -> ir::Value {
    let fi = fid.0 as usize;
    let num_params = ctx.prog.funcs[fi].params.len();
    let mut call_args = Vec::with_capacity(num_params + usize::from(env_v.is_some()));
    if let Some(ev) = env_v {
        call_args.push(ev);
    }
    for (pidx, (ev, slot)) in all_evs.iter().take(num_params).enumerate() {
        let cur = load_root_or(fs, b, *slot, ev.val);
        let want = direct_param_repr(ctx.prog, ctx.facts, fi, pidx);
        call_args.push(convert_repr(b, ExprVal { val: cur, ..*ev }, want));
    }
    for pidx in all_evs.len()..num_params {
        let want = direct_param_repr(ctx.prog, ctx.facts, fi, pidx);
        let nil_ev = ExprVal { val: emit(b).iconst(I64, VAL_NIL as i64), repr: Repr::Val, ty: ValType::Nil };
        call_args.push(convert_repr(b, nil_ev, want));
    }
    let direct_id = ctx.func_decls[fi].direct_id.expect("reachable direct method");
    let fref = ctx.module.declare_func_in_func(direct_id, b.func);
    let call_inst = emit(b).call(fref, &call_args);
    b.inst_results(call_inst)[0]
}

pub(super) fn emit_pic_direct_hit(
    ctx: &mut CodegenCtx<'_>,
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    fid: FuncId,
    pic_slot: usize,
    all_slots: &[(ir::Value, Option<usize>)],
) -> ir::Value {
    let fi = fid.0 as usize;
    let num_params = ctx.prog.funcs[fi].params.len();
    let has_env = direct_has_env(ctx.prog, fi);
    let mut call_args = Vec::with_capacity(num_params + usize::from(has_env));
    if has_env {
        call_args.push(load_pic_fn(ctx, b, pic_slot));
    }
    for (pidx, item) in all_slots.iter().take(num_params).enumerate() {
        let raw = load_root_or(fs, b, item.1, item.0);
        let lid = ctx.prog.funcs[fi].params[pidx].0 as usize;
        let ty = ctx.facts.local_types[fi][lid];
        let want = direct_param_repr(ctx.prog, ctx.facts, fi, pidx);
        call_args.push(convert_repr(b, ExprVal { val: raw, repr: Repr::Val, ty }, want));
    }
    for pidx in all_slots.len()..num_params {
        let want = direct_param_repr(ctx.prog, ctx.facts, fi, pidx);
        let nil_ev = ExprVal { val: emit(b).iconst(I64, VAL_NIL as i64), repr: Repr::Val, ty: ValType::Nil };
        call_args.push(convert_repr(b, nil_ev, want));
    }
    let direct_id = ctx.func_decls[fi].direct_id.expect("reachable direct method");
    let fref = ctx.module.declare_func_in_func(direct_id, b.func);
    let call_inst = emit(b).call(fref, &call_args);
    b.inst_results(call_inst)[0]
}

pub(super) fn emit_indirect_closure_call(
    ctx: &CodegenCtx<'_>,
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    cls_val: ir::Value,
    all_slots: &[(ir::Value, Option<usize>)],
) -> ir::Value {
    let cls_ptr = make_arr_base(b, cls_val);
    let fn_addr = emit(b).load(I64, MemFlagsData::trusted(), cls_ptr, CLOSURE_FN_OFF as i32);
    let args_addr = pack_args_to_stack(fs, b, all_slots);
    let nargs_v = emit(b).iconst(I64, all_slots.len() as i64);
    let sig = uniform_lua_sig(ctx.module.isa().default_call_conv());
    let sig_ref = b.import_signature(sig);
    let call_inst = emit(b).call_indirect(sig_ref, fn_addr, &[cls_val, nargs_v, args_addr]);
    b.inst_results(call_inst)[0]
}

fn emit_pic_miss(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    method: StrId,
    pic_slot: usize,
    all_slots: &[(ir::Value, Option<usize>)],
    multi_ret: bool,
) -> ir::Value {
    let recv_v = load_root_or(fs, b, all_slots[0].1, all_slots[0].0);
    let key_v = ctx.str_val_expr(b, method);
    let gv = ctx.module.declare_data_in_func(ctx.globals_data, b.func);
    let gbase = emit(b).symbol_value(I64, gv);
    let pic_ptr = emit(b).iadd_imm_s(gbase, (pic_slot * PTR_ALIGN) as i64);
    let fref = ctx.module.declare_func_in_func(ctx.rt.pic_method, b.func);
    let call_inst = emit(b).call(fref, &[recv_v, key_v, pic_ptr]);
    let callee_v = b.inst_results(call_inst)[0];
    invoke_rooted_rt_call(ctx, fs, b, callee_v, None, all_slots, multi_ret)
}

fn emit_dynamic_call(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    call_id: u32,
    callee: &IrExpr,
    args: &[IrExpr],
    multi_ret: bool,
) -> ExprVal {
    let saved = fs.temp_cursor;
    let c_ev = emit_expr(ctx, fs, b, fidx, callee);
    let c_raw = to_val(b, c_ev);
    let c_slot = push_temp_root(fs, b, c_raw);
    let rooted_args = eval_and_root_args(ctx, fs, b, fidx, args);
    let res_ty = ctx.facts.call_ret_types[call_id as usize];
    let res = if !multi_ret {
        emit_dyn_fn_fast(ctx, fs, b, c_raw, c_slot, &rooted_args)
    } else {
        invoke_rooted_rt_call(ctx, fs, b, c_raw, c_slot, &rooted_args, true)
    };
    fs.restore_temp_roots(b, saved);
    ExprVal { val: res, repr: Repr::Val, ty: res_ty }
}

fn emit_dyn_fn_fast(
    ctx: &mut CodegenCtx<'_>,
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    c_raw: ir::Value,
    c_slot: Option<usize>,
    rooted_args: &[(ir::Value, Option<usize>)],
) -> ir::Value {
    let c_cur = load_root_or(fs, b, c_slot, c_raw);
    let tag = tag_of_ir(b, c_cur);
    let is_fn = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_FN as i64);
    let (fast_blk, slow_blk, merge) = (b.create_block(), b.create_block(), b.create_block());
    b.append_block_param(merge, I64);
    emit(b).brif(is_fn, fast_blk, &[], slow_blk, &[]);
    b.switch_to_block(fast_blk);
    b.seal_block(fast_blk);
    let fast_v = emit_indirect_closure_call(ctx, fs, b, c_cur, rooted_args);
    emit(b).jump(merge, &[fast_v.into()]);
    b.switch_to_block(slow_blk);
    b.seal_block(slow_blk);
    let slow_v = invoke_rooted_rt_call(ctx, fs, b, c_raw, c_slot, rooted_args, false);
    emit(b).jump(merge, &[slow_v.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    b.block_params(merge)[0]
}

pub(super) fn eval_and_root_args(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    args: &[IrExpr],
) -> Vec<(ir::Value, Option<usize>)> {
    let mut out = Vec::with_capacity(args.len());
    for a in args {
        let ev = emit_expr(ctx, fs, b, fidx, a);
        let v = to_val(b, ev);
        let slot = push_temp_root(fs, b, v);
        out.push((v, slot));
    }
    out
}

pub(super) fn invoke_rooted_rt_call(
    ctx: &mut CodegenCtx<'_>,
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    callee_raw: ir::Value,
    callee_slot: Option<usize>,
    args: &[(ir::Value, Option<usize>)],
    multi_ret: bool,
) -> ir::Value {
    let args_addr = pack_args_to_stack(fs, b, args);
    let callee_cur = load_root_or(fs, b, callee_slot, callee_raw);
    if multi_ret {
        store_extra_ret_count(ctx, b, 1);
    }
    let nargs_v = emit(b).iconst(I64, args.len() as i64);
    let fref = ctx.module.declare_func_in_func(ctx.rt.call, b.func);
    let call_inst = emit(b).call(fref, &[callee_cur, nargs_v, args_addr]);
    b.inst_results(call_inst)[0]
}

fn pack_args_to_stack(
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    args: &[(ir::Value, Option<usize>)],
) -> ir::Value {
    if args.is_empty() {
        return emit(b).iconst(I64, 0);
    }
    let slot = b.create_sized_stack_slot(StackSlotData::new(
        StackSlotKind::ExplicitSlot,
        (args.len() * PTR_ALIGN) as u32,
        STACK_ALIGN_SHIFT,
    ));
    for (idx, item) in args.iter().enumerate() {
        let v = load_root_or(fs, b, item.1, item.0);
        emit(b).stack_store(I64, v, slot, (idx * PTR_ALIGN) as i32);
    }
    emit(b).stack_addr(I64, slot, 0)
}
