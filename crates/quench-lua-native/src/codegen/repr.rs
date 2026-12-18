//! Value representation conversions (`Val`, `I64`, `F64`, `Bool`) and tag helpers for Cranelift IR.

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::types::{F64, I64, I8};
use cranelift_codegen::ir::{self, Block, InstBuilder, MemFlagsData};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::Module;

use crate::abi::{
    ARR_SIZED_VAL, INT_NIL_SENTINEL, PAYLOAD_MASK, QNAN_TAG_MIN, TAG_ARR_BASE, TAG_INT,
    TAG_INT_BASE, VAL_FALSE, VAL_NIL, VAL_TRUE,
};
use crate::types::ValType;

use super::{emit, CodegenCtx};

const SHIFT_SIGN_EXT: i64 = 16;
const TAG_SHIFT_I64: i64 = 48;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Repr {
    Val,
    I64,
    IntOrNil,
    F64,
    Bool,
}

#[derive(Clone, Copy)]
pub(super) struct ExprVal {
    pub(super) val: ir::Value,
    pub(super) repr: Repr,
    pub(super) ty: ValType,
}

#[inline]
pub(super) fn repr_for_ty(ty: ValType) -> Repr {
    match ty {
        ValType::Int => Repr::I64,
        ValType::Float => Repr::F64,
        ValType::Bool => Repr::Bool,
        _ => Repr::Val,
    }
}

pub(super) fn to_val(b: &mut FunctionBuilder<'_>, ev: ExprVal) -> ir::Value {
    match ev.repr {
        Repr::Val => ev.val,
        Repr::I64 => {
            let masked = emit(b).band_imm_s(ev.val, PAYLOAD_MASK as i64);
            let tag = emit(b).iconst(I64, TAG_INT_BASE as i64);
            emit(b).bor(masked, tag)
        }
        Repr::IntOrNil => {
            let is_nil = emit(b).icmp_imm_s(IntCC::Equal, ev.val, INT_NIL_SENTINEL);
            let masked = emit(b).band_imm_s(ev.val, PAYLOAD_MASK as i64);
            let tag = emit(b).iconst(I64, TAG_INT_BASE as i64);
            let boxed = emit(b).bor(masked, tag);
            let nil = emit(b).iconst(I64, VAL_NIL as i64);
            emit(b).select(is_nil, nil, boxed)
        }
        Repr::F64 => emit(b).bitcast(I64, MemFlagsData::new(), ev.val),
        Repr::Bool => {
            let tv = emit(b).iconst(I64, VAL_TRUE as i64);
            let fv = emit(b).iconst(I64, VAL_FALSE as i64);
            emit(b).select(ev.val, tv, fv)
        }
    }
}

pub(super) fn to_bool(b: &mut FunctionBuilder<'_>, ev: ExprVal) -> ir::Value {
    match ev.repr {
        Repr::Bool => ev.val,
        Repr::I64 | Repr::F64 => emit(b).iconst(I8, 1),
        Repr::IntOrNil => emit(b).icmp_imm_s(IntCC::NotEqual, ev.val, INT_NIL_SENTINEL),
        Repr::Val => {
            let nil = emit(b).iconst(I64, VAL_NIL as i64);
            let x = emit(b).bxor(ev.val, nil);
            emit(b).icmp_imm_u(IntCC::UnsignedGreaterThan, x, 1)
        }
    }
}

pub(super) fn convert_repr(b: &mut FunctionBuilder<'_>, ev: ExprVal, want: Repr) -> ir::Value {
    match (ev.repr, want) {
        (a, b_) if a == b_ => ev.val,
        (Repr::IntOrNil, Repr::I64) | (Repr::I64, Repr::IntOrNil) => ev.val,
        (_, Repr::Val) => to_val(b, ev),
        (_, Repr::Bool) => to_bool(b, ev),
        (Repr::Val, Repr::IntOrNil) => {
            if ev.ty == ValType::Nil {
                return emit(b).iconst(I64, INT_NIL_SENTINEL);
            }
            let is_nil = emit(b).icmp_imm_s(IntCC::Equal, ev.val, VAL_NIL as i64);
            let s = emit(b).iconst(I64, INT_NIL_SENTINEL);
            let i = sign_ext_i48(b, ev.val);
            emit(b).select(is_nil, s, i)
        }
        (Repr::F64, Repr::IntOrNil) | (Repr::F64, Repr::I64) => emit(b).fcvt_to_sint(I64, ev.val),
        (Repr::Val, Repr::I64) => sign_ext_i48(b, ev.val),
        (Repr::Val, Repr::F64) => emit(b).bitcast(F64, MemFlagsData::new(), ev.val),
        (Repr::I64 | Repr::IntOrNil, Repr::F64) => emit(b).fcvt_from_sint(F64, ev.val),
        _ => to_val(b, ev),
    }
}

pub(super) fn val_to_f64(ctx: &mut CodegenCtx<'_>, b: &mut FunctionBuilder<'_>, ev: ExprVal) -> ir::Value {
    if ev.repr == Repr::F64 {
        return ev.val;
    }
    if ev.repr == Repr::I64 {
        return emit(b).fcvt_from_sint(F64, ev.val);
    }
    if ev.repr == Repr::IntOrNil {
        let boxed = to_val(b, ev);
        return val_to_f64_dynamic(ctx, b, boxed);
    }
    if ev.ty == ValType::Float {
        return emit(b).bitcast(F64, MemFlagsData::new(), ev.val);
    }
    val_to_f64_dynamic(ctx, b, ev.val)
}

fn val_to_f64_dynamic(ctx: &mut CodegenCtx<'_>, b: &mut FunctionBuilder<'_>, val: ir::Value) -> ir::Value {
    let flt_blk = b.create_block();
    let chk_int = b.create_block();
    let int_blk = b.create_block();
    let slow_blk = b.create_block();
    let merge = b.create_block();
    b.append_block_param(merge, F64);
    let is_flt = emit(b).icmp_imm_u(IntCC::UnsignedLessThan, val, QNAN_TAG_MIN as i64);
    emit(b).brif(is_flt, flt_blk, &[], chk_int, &[]);
    emit_f64_fast_arm(b, flt_blk, merge, val);
    b.switch_to_block(chk_int);
    b.seal_block(chk_int);
    let tag = tag_of_ir(b, val);
    let is_int = emit(b).icmp_imm_s(IntCC::Equal, tag, TAG_INT as i64);
    emit(b).brif(is_int, int_blk, &[], slow_blk, &[]);
    b.switch_to_block(int_blk);
    b.seal_block(int_blk);
    let i = sign_ext_i48(b, val);
    let fi = emit(b).fcvt_from_sint(F64, i);
    emit(b).jump(merge, &[fi.into()]);
    b.switch_to_block(slow_blk);
    b.seal_block(slow_blk);
    let fref = ctx.module.declare_func_in_func(ctx.rt.to_f64, b.func);
    let call_inst = emit(b).call(fref, &[val]);
    let fslow = b.inst_results(call_inst)[0];
    emit(b).jump(merge, &[fslow.into()]);
    b.switch_to_block(merge);
    b.seal_block(merge);
    b.block_params(merge)[0]
}

fn emit_f64_fast_arm(b: &mut FunctionBuilder<'_>, flt_blk: Block, merge: Block, val: ir::Value) {
    b.switch_to_block(flt_blk);
    b.seal_block(flt_blk);
    let f = emit(b).bitcast(F64, MemFlagsData::new(), val);
    emit(b).jump(merge, &[f.into()]);
}

#[inline]
fn sign_ext_i48(b: &mut FunctionBuilder<'_>, val: ir::Value) -> ir::Value {
    let sh = emit(b).ishl_imm_s(val, SHIFT_SIGN_EXT);
    emit(b).sshr_imm_s(sh, SHIFT_SIGN_EXT)
}

pub(super) fn is_tag_arr_or_unboxed(ty: ValType) -> Option<(u16, bool, bool, u16)> {
    match ty {
        ValType::Arr(k, maybe_nil, track_len, eid) => Some((k, maybe_nil, track_len, eid)),
        ValType::SizedArr(_, maybe_nil, eid) => Some((ARR_SIZED_VAL, maybe_nil, false, eid)),
        _ => None,
    }
}

pub(super) fn tag_of_ir(b: &mut FunctionBuilder<'_>, val: ir::Value) -> ir::Value {
    emit(b).ushr_imm_u(val, TAG_SHIFT_I64)
}

pub(super) fn make_arr_base(b: &mut FunctionBuilder<'_>, val: ir::Value) -> ir::Value {
    let _ = TAG_ARR_BASE;
    let mask = emit(b).iconst(I64, PAYLOAD_MASK as i64);
    emit(b).band(val, mask)
}
