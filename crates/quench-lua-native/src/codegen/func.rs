//! Function prologue/epilogue, local/upval/global access, and uniform wrapper emission.

use cranelift_codegen::ir::types::{F64, I64, I8};
use cranelift_codegen::ir::{self, AbiParam, Block, InstBuilder, MemFlagsData, UserFuncName};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::Module;

use crate::abi::{CLOSURE_ENV_OFF, INT_NIL_SENTINEL, PAYLOAD_MASK, PTR_ALIGN, UPVAL_VAL_OFF, VAL_NIL};
use crate::hir::{CaptureKind, GlobalId, LocalId, ProgramHir, UpvalId};
use crate::types::{ProgramFacts, ValType};

use super::budget::block_has_calls;
pub(super) use super::repr::{
    convert_repr, is_tag_arr_or_unboxed, make_arr_base, repr_for_ty, tag_of_ir, to_bool, to_val,
    val_to_f64, ExprVal, Repr,
};
use super::{emit, uniform_lua_sig, CodegenCtx};

#[derive(Clone, Copy)]
pub(super) enum VarSlot {
    Unboxed(Variable, ValType),
    Boxed(Variable),
}

pub(super) struct FuncState {
    pub(super) env_param: ir::Value,
    pub(super) slots: Vec<VarSlot>,
    pub(super) loop_exits: Vec<Block>,
    pub(super) hoisted_arrs: Vec<(LocalId, u16, Variable, LocalId, i64)>,
    pub(super) hoisted_arr_ptrs: Vec<(LocalId, u16, Variable, Variable)>,
    pub(super) has_calls: bool,
    pub(super) proven_non_nil: Vec<LocalId>,
}

#[inline]
pub(super) fn direct_has_env(prog: &ProgramHir, fidx: usize) -> bool {
    !prog.funcs[fidx].upvals.is_empty()
}

pub(super) fn direct_param_repr(
    prog: &ProgramHir,
    facts: &ProgramFacts,
    fidx: usize,
    pidx: usize,
) -> Repr {
    if fidx == 0 || facts.func_escapes[fidx] {
        return Repr::Val;
    }
    let lid = prog.funcs[fidx].params[pidx].0 as usize;
    if prog.funcs[fidx].local_captures[lid] == CaptureKind::MutableBox {
        Repr::Val
    } else {
        repr_for_ty(facts.local_types[fidx][lid])
    }
}

pub(super) fn direct_ret_repr(facts: &ProgramFacts, fidx: usize) -> Repr {
    if fidx == 0 || facts.func_escapes[fidx] {
        Repr::Val
    } else {
        repr_for_ty(facts.func_returns[fidx])
    }
}

#[inline]
pub(super) fn clif_ty_for_repr(repr: Repr) -> ir::Type {
    match repr {
        Repr::F64 => F64,
        Repr::Bool => I8,
        Repr::I64 | Repr::IntOrNil | Repr::Val => I64,
    }
}

pub(super) fn direct_lua_sig(
    prog: &ProgramHir,
    facts: &ProgramFacts,
    call_conv: cranelift_codegen::isa::CallConv,
    fidx: usize,
) -> ir::Signature {
    let mut sig = ir::Signature::new(call_conv);
    if direct_has_env(prog, fidx) {
        sig.params.push(AbiParam::new(I64));
    }
    for pidx in 0..prog.funcs[fidx].params.len() {
        let repr = direct_param_repr(prog, facts, fidx, pidx);
        sig.params.push(AbiParam::new(clif_ty_for_repr(repr)));
    }
    sig.returns.push(AbiParam::new(clif_ty_for_repr(direct_ret_repr(facts, fidx))));
    sig
}

pub(super) fn compile_lua_func(
    ctx: &mut CodegenCtx<'_>,
    fb_ctx: &mut FunctionBuilderContext,
    fidx: usize,
    hot: bool,
) -> super::compile_par::PendingFunc {
    let call_conv = ctx.module.isa().default_call_conv();
    let sig = direct_lua_sig(ctx.prog, ctx.facts, call_conv, fidx);
    let mut func = ir::Function::with_name_signature(UserFuncName::user(0, fidx as u32), sig);
    let mut b = FunctionBuilder::new(&mut func, fb_ctx);
    let entry = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    b.seal_block(entry);
    let mut fs = init_func_state(ctx, &mut b, fidx, entry);
    let body = ctx.prog.funcs[fidx].body.clone();
    let term = super::stmt::emit_block(ctx, &mut fs, &mut b, fidx, &body);
    if !term {
        if fs.has_calls && (ctx.facts.func_called_multi_ret[fidx] || ctx.facts.func_escapes[fidx]) {
            store_extra_ret_count(ctx, &mut b, 0);
        }
        let ret_v = default_val_for_repr(&mut b, direct_ret_repr(ctx.facts, fidx));
        emit_return(ctx, &mut fs, &mut b, ret_v);
    }
    b.finalize(ctx.module.isa().frontend_config());
    let clif_id = ctx.func_decls[fidx].direct_id.expect("reachable func direct_id");
    super::compile_par::PendingFunc { id: clif_id, func, hot }
}

fn default_val_for_repr(b: &mut FunctionBuilder<'_>, repr: Repr) -> ir::Value {
    match repr {
        Repr::F64 => emit(b).f64const(0.0),
        Repr::Bool => emit(b).iconst(I8, 0),
        Repr::I64 => emit(b).iconst(I64, 0),
        Repr::IntOrNil => emit(b).iconst(I64, INT_NIL_SENTINEL),
        Repr::Val => emit(b).iconst(I64, VAL_NIL as i64),
    }
}

fn init_func_state(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    entry: Block,
) -> FuncState {
    let f = &ctx.prog.funcs[fidx];
    let slots = allocate_var_slots(ctx, b, fidx);
    let has_calls = block_has_calls(&f.body);
    let env_param = if direct_has_env(ctx.prog, fidx) {
        b.block_params(entry)[0]
    } else {
        emit(b).iconst(I64, 0)
    };
    let mut fs = FuncState {
        env_param,
        slots,
        loop_exits: Vec::new(),
        hoisted_arrs: Vec::new(),
        hoisted_arr_ptrs: Vec::new(),
        has_calls,
        proven_non_nil: Vec::new(),
    };
    init_params_and_locals(ctx, &mut fs, b, fidx, entry);
    fs
}

pub(super) fn is_immutable_local(prog: &ProgramHir, fidx: usize, lid: LocalId) -> bool {
    let i = lid.0 as usize;
    prog.funcs[fidx].local_reassigned[i] == 0 && prog.funcs[fidx].local_captures[i] != CaptureKind::MutableBox
}

pub(super) fn mark_proven_non_nil(prog: &ProgramHir, fs: &mut FuncState, fidx: usize, lid: LocalId) {
    if is_immutable_local(prog, fidx, lid) && !fs.proven_non_nil.contains(&lid) {
        fs.proven_non_nil.push(lid);
    }
}

fn allocate_var_slots(
    ctx: &CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
) -> Vec<VarSlot> {
    let f = &ctx.prog.funcs[fidx];
    let mut slots = Vec::with_capacity(f.num_locals);
    for lid in 0..f.num_locals {
        let ty = ctx.facts.local_types[fidx][lid];
        if f.local_captures[lid] == CaptureKind::MutableBox {
            slots.push(VarSlot::Boxed(b.declare_var(I64)));
        } else {
            slots.push(VarSlot::Unboxed(b.declare_var(clif_ty_for(ty)), ty));
        }
    }
    slots
}

#[inline]
fn clif_ty_for(ty: ValType) -> ir::Type {
    clif_ty_for_repr(repr_for_ty(ty))
}

fn init_params_and_locals(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    entry: Block,
) {
    let params = ctx.prog.funcs[fidx].params.clone();
    let param_off = usize::from(direct_has_env(ctx.prog, fidx));
    for (pidx, lid) in params.iter().enumerate() {
        let pval = b.block_params(entry)[param_off + pidx];
        let p_repr = direct_param_repr(ctx.prog, ctx.facts, fidx, pidx);
        match fs.slots[lid.0 as usize] {
            VarSlot::Unboxed(var, ty) => {
                let raw = convert_repr(b, ExprVal { val: pval, repr: p_repr, ty }, repr_for_ty(ty));
                b.def_var(var, raw);
            }
            VarSlot::Boxed(var) => {
                let ty = ctx.facts.local_types[fidx][lid.0 as usize];
                let boxed = to_val(b, ExprVal { val: pval, repr: p_repr, ty });
                let box_v = call_rt_upval_new(ctx, b, boxed);
                b.def_var(var, box_v);
            }
        }
    }
    init_non_param_locals(ctx, fs, b, fidx, &params);
}

fn init_non_param_locals(
    ctx: &mut CodegenCtx<'_>,
    fs: &mut FuncState,
    b: &mut FunctionBuilder<'_>,
    fidx: usize,
    params: &[LocalId],
) {
    for idx in 0..ctx.prog.funcs[fidx].num_locals {
        if params.iter().any(|p| p.0 as usize == idx) {
            continue;
        }
        match fs.slots[idx] {
            VarSlot::Boxed(var) => {
                let nil = emit(b).iconst(I64, VAL_NIL as i64);
                let box_v = call_rt_upval_new(ctx, b, nil);
                b.def_var(var, box_v);
            }
            VarSlot::Unboxed(var, ty) => {
                let zero = default_val_for_repr(b, repr_for_ty(ty));
                b.def_var(var, zero);
            }
        }
    }
}

pub(super) fn call_rt_upval_new(
    ctx: &mut CodegenCtx<'_>,
    b: &mut FunctionBuilder<'_>,
    val: ir::Value,
) -> ir::Value {
    let fref = ctx.module.declare_func_in_func(ctx.rt.upval_new, b.func);
    let inst = emit(b).call(fref, &[val]);
    b.inst_results(inst)[0]
}

pub(super) fn store_extra_ret_count(ctx: &mut CodegenCtx<'_>, b: &mut FunctionBuilder<'_>, count: usize) {
    let gv = ctx.module.declare_data_in_func(ctx.rt.extra_ret_count, b.func);
    let addr = emit(b).symbol_value(I64, gv);
    let val = emit(b).iconst(I64, count as i64);
    emit(b).store(MemFlagsData::trusted(), val, addr, 0);
}

pub(super) fn load_local_val(fs: &FuncState, b: &mut FunctionBuilder<'_>, lid: LocalId) -> ExprVal {
    match fs.slots[lid.0 as usize] {
        VarSlot::Unboxed(var, ty) => ExprVal { val: b.use_var(var), repr: repr_for_ty(ty), ty },
        VarSlot::Boxed(var) => {
            let box_v = b.use_var(var);
            let mask = emit(b).iconst(I64, PAYLOAD_MASK as i64);
            let ptr = emit(b).band(box_v, mask);
            let v = emit(b).load(I64, MemFlagsData::trusted(), ptr, UPVAL_VAL_OFF as i32);
            ExprVal { val: v, repr: Repr::Val, ty: ValType::Any }
        }
    }
}

pub(super) fn store_local_val(
    fs: &FuncState,
    b: &mut FunctionBuilder<'_>,
    lid: LocalId,
    ev: ExprVal,
) {
    match fs.slots[lid.0 as usize] {
        VarSlot::Unboxed(var, ty) => {
            let raw = convert_repr(b, ev, repr_for_ty(ty));
            b.def_var(var, raw);
        }
        VarSlot::Boxed(var) => {
            let val = to_val(b, ev);
            let box_v = b.use_var(var);
            let mask = emit(b).iconst(I64, PAYLOAD_MASK as i64);
            let ptr = emit(b).band(box_v, mask);
            emit(b).store(MemFlagsData::trusted(), val, ptr, UPVAL_VAL_OFF as i32);
        }
    }
}

pub(super) fn load_env_ptr(fs: &FuncState, b: &mut FunctionBuilder<'_>) -> ir::Value {
    make_arr_base(b, fs.env_param)
}

pub(super) fn load_upval(fs: &FuncState, b: &mut FunctionBuilder<'_>, uid: UpvalId, is_box: bool) -> ir::Value {
    let env_ptr = load_env_ptr(fs, b);
    let off = (CLOSURE_ENV_OFF + uid.0 as usize * PTR_ALIGN) as i32;
    let raw = emit(b).load(I64, MemFlagsData::trusted(), env_ptr, off);
    if !is_box {
        return raw;
    }
    let mask = emit(b).iconst(I64, PAYLOAD_MASK as i64);
    let ptr = emit(b).band(raw, mask);
    emit(b).load(I64, MemFlagsData::trusted(), ptr, UPVAL_VAL_OFF as i32)
}

pub(super) fn store_upval(fs: &FuncState, b: &mut FunctionBuilder<'_>, uid: UpvalId, is_box: bool, val: ir::Value) {
    let env_ptr = load_env_ptr(fs, b);
    let off = (CLOSURE_ENV_OFF + uid.0 as usize * PTR_ALIGN) as i32;
    if !is_box {
        emit(b).store(MemFlagsData::trusted(), val, env_ptr, off);
        return;
    }
    let box_v = emit(b).load(I64, MemFlagsData::trusted(), env_ptr, off);
    let mask = emit(b).iconst(I64, PAYLOAD_MASK as i64);
    let ptr = emit(b).band(box_v, mask);
    emit(b).store(MemFlagsData::trusted(), val, ptr, UPVAL_VAL_OFF as i32);
}

pub(super) fn load_global(ctx: &mut CodegenCtx<'_>, b: &mut FunctionBuilder<'_>, gid: GlobalId) -> ir::Value {
    let gv = ctx.module.declare_data_in_func(ctx.globals_data, b.func);
    let base = emit(b).symbol_value(I64, gv);
    emit(b).load(I64, MemFlagsData::trusted(), base, (gid.0 as usize * PTR_ALIGN) as i32)
}

pub(super) fn store_global(ctx: &mut CodegenCtx<'_>, b: &mut FunctionBuilder<'_>, gid: GlobalId, val: ir::Value) {
    let gv = ctx.module.declare_data_in_func(ctx.globals_data, b.func);
    let base = emit(b).symbol_value(I64, gv);
    emit(b).store(MemFlagsData::trusted(), val, base, (gid.0 as usize * PTR_ALIGN) as i32);
}

pub(super) fn emit_return(ctx: &CodegenCtx<'_>, fs: &FuncState, b: &mut FunctionBuilder<'_>, val: ir::Value) {
    let _ = (ctx, fs);
    emit(b).return_(&[val]);
}

pub(super) fn compile_uniform_wrapper(
    ctx: &mut CodegenCtx<'_>,
    fb_ctx: &mut FunctionBuilderContext,
    fidx: usize,
    hot: bool,
) -> super::compile_par::PendingFunc {
    let call_conv = ctx.module.isa().default_call_conv();
    let wrap_sig = uniform_lua_sig(call_conv);
    let num_params = ctx.prog.funcs[fidx].params.len();
    let mut func = ir::Function::with_name_signature(UserFuncName::user(1, fidx as u32), wrap_sig);
    let mut b = FunctionBuilder::new(&mut func, fb_ctx);
    let entry = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    b.seal_block(entry);
    let (env, nargs, args_ptr) = (b.block_params(entry)[0], b.block_params(entry)[1], b.block_params(entry)[2]);
    let mut call_args = Vec::with_capacity(1 + num_params);
    if direct_has_env(ctx.prog, fidx) {
        call_args.push(env);
    }
    for idx in 0..num_params {
        let raw = load_opt_arg(&mut b, nargs, args_ptr, idx);
        let lid = ctx.prog.funcs[fidx].params[idx].0 as usize;
        let ty = ctx.facts.local_types[fidx][lid];
        let want = direct_param_repr(ctx.prog, ctx.facts, fidx, idx);
        call_args.push(convert_repr(&mut b, ExprVal { val: raw, repr: Repr::Val, ty }, want));
    }
    let direct_id = ctx.func_decls[fidx].direct_id.expect("reachable wrapper target");
    let fref = ctx.module.declare_func_in_func(direct_id, b.func);
    let inst = emit(&mut b).call(fref, &call_args);
    let res = b.inst_results(inst)[0];
    let ret_repr = direct_ret_repr(ctx.facts, fidx);
    let boxed = to_val(&mut b, ExprVal { val: res, repr: ret_repr, ty: ctx.facts.func_returns[fidx] });
    emit(&mut b).return_(&[boxed]);
    b.finalize(ctx.module.isa().frontend_config());
    let wrap_id = ctx.func_decls[fidx].wrap_id.expect("checked in compile_all_funcs");
    super::compile_par::PendingFunc { id: wrap_id, func, hot }
}

fn load_opt_arg(
    b: &mut FunctionBuilder<'_>,
    nargs: ir::Value,
    args_ptr: ir::Value,
    idx: usize,
) -> ir::Value {
    let has_arg = emit(b).icmp_imm_u(ir::condcodes::IntCC::UnsignedGreaterThan, nargs, idx as i64);
    let then_blk = b.create_block();
    let else_blk = b.create_block();
    let merge = b.create_block();
    b.append_block_param(merge, I64);
    emit(b).brif(has_arg, then_blk, &[], else_blk, &[]);
    b.switch_to_block(then_blk);
    b.seal_block(then_blk);
    let v = emit(b).load(I64, MemFlagsData::trusted(), args_ptr, (idx * PTR_ALIGN) as i32);
    emit(b).jump(merge, &[v.into()]);
    b.switch_to_block(else_blk);
    b.seal_block(else_blk);
    let nil = emit(b).iconst(I64, VAL_NIL as i64);
    emit(b).jump(merge, &[nil.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    b.block_params(merge)[0]
}
