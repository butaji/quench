//! Function call, method call, CallKnown, CallArray, and multi-return tail emission.

use super::Compiler;
use super::scope::{
    HELPER_PACK_SPREAD, HELPER_PACK_TAIL, HELPER_RET, HELPER_RET_SPREAD, HELPER_RET_TAIL,
    resolve_known_sibling_callee,
};
use crate::ast::{CallExpr, Expr};
use quench_runtime::bytecode::{ImmediateLayout, Op, RETURN_REGISTER, Register};

impl Compiler {
    pub(super) fn compile_call_expr(&mut self, call: &CallExpr, dst: Register, tail: bool) {
        if let Some(method_name) = &call.method {
            self.compile_method_call(call, method_name, dst, tail);
            return;
        }
        if let Expr::Name(name, _) = &*call.callee
            && !has_trailing_multival(&call.args)
            && let Some(fid) = resolve_known_sibling_callee(&self.fn_stack, self.cur_fn, name)
            && u16::try_from(fid).is_ok()
        {
            self.compile_known_call(fid, &call.args, call.span.offset, dst, tail);
            return;
        }
        let saved = self.fn_mut().next_reg;
        let callee_reg = self.fn_mut().alloc_reg();
        let this_reg = self.fn_mut().alloc_reg();
        self.compile_expr_single(&call.callee, callee_reg);
        let cu = self.prog.const_undefined();
        self.fn_mut().emit(Op::LoadConst, this_reg, 0, 0, cu);
        self.finish_dynamic_call(callee_reg, this_reg, None, &call.args, call.span.offset, dst, tail);
        self.fn_mut().next_reg = saved;
    }

    fn compile_method_call(
        &mut self,
        call: &CallExpr,
        method_name: &str,
        dst: Register,
        tail: bool,
    ) {
        let saved = self.fn_mut().next_reg;
        let recv_reg = self.fn_mut().alloc_reg();
        let callee_reg = self.fn_mut().alloc_reg();
        let this_reg = self.fn_mut().alloc_reg();
        self.compile_expr_single(&call.callee, recv_reg);
        let atom = self.prog.intern(method_name);
        let site = self.prog.next_cache_site();
        self.fn_mut().emit(Op::GetField, callee_reg, recv_reg, site, atom);
        let cu = self.prog.const_undefined();
        self.fn_mut().emit(Op::LoadConst, this_reg, 0, 0, cu);
        self.finish_dynamic_call(callee_reg, this_reg, Some(recv_reg), &call.args, call.span.offset, dst, tail);
        self.fn_mut().next_reg = saved;
    }

    fn compile_known_call(
        &mut self,
        fid: u32,
        args: &[Expr],
        span_offset: u32,
        dst: Register,
        tail: bool,
    ) {
        let Ok(fid_u16) = u16::try_from(fid) else {
            return;
        };
        let saved = self.fn_mut().next_reg;
        let base = self.fn_mut().alloc_regs(args.len() as u16);
        for (i, arg) in args.iter().enumerate() {
            self.compile_expr_single(arg, base + i as u16);
        }
        let target_dst = if tail { dst | RETURN_REGISTER } else { dst };
        let imm = ImmediateLayout::call_immediate(base, args.len() as u16, false, false);
        let call_pc = self.fn_mut().emit(Op::CallKnown, target_dst, fid_u16, 0, imm);
        self.fn_mut().record_pc_offset(call_pc, span_offset);
        self.fn_mut().next_reg = saved;
    }

    fn finish_dynamic_call(
        &mut self,
        callee_reg: Register,
        this_reg: Register,
        first_arg: Option<Register>,
        args: &[Expr],
        span_offset: u32,
        dst: Register,
        tail: bool,
    ) {
        let prefix_count = args.len() + usize::from(first_arg.is_some());
        if has_trailing_multival(args) {
            let arr_reg = self.fn_mut().alloc_reg();
            self.build_packed_call_args(first_arg, args, arr_reg);
            let target_dst = if tail { dst | RETURN_REGISTER } else { dst };
            let imm = ImmediateLayout::call_immediate(arr_reg, 1, false, false);
            let call_pc = self
                .fn_mut()
                .emit(Op::CallArray, target_dst, callee_reg, this_reg, imm);
            self.fn_mut().record_pc_offset(call_pc, span_offset);
            return;
        }
        let base = self.fn_mut().alloc_regs(prefix_count as u16);
        let mut idx = 0_u16;
        if let Some(recv) = first_arg {
            self.fn_mut().emit(Op::Move, base, recv, 0, 0);
            idx += 1;
        }
        for arg in args {
            self.compile_expr_single(arg, base + idx);
            idx += 1;
        }
        let call_pc = self.emit_direct_call(callee_reg, this_reg, base, prefix_count as u16, dst, tail);
        self.fn_mut().record_pc_offset(call_pc, span_offset);
    }

    pub(super) fn build_packed_call_args(
        &mut self,
        first_arg: Option<Register>,
        args: &[Expr],
        out_arr_reg: Register,
    ) {
        let saved = self.fn_mut().next_reg;
        let helper_reg = self.fn_mut().alloc_reg();
        let undef_reg = self.fn_mut().alloc_reg();
        let cu = self.prog.const_undefined();
        self.fn_mut().emit(Op::LoadConst, undef_reg, 0, 0, cu);
        let prefix_len = args.len().saturating_sub(1) + usize::from(first_arg.is_some());
        let arg_base = self.fn_mut().alloc_regs((prefix_len + 1) as u16);
        let tail_reg = arg_base + self.emit_packed_prefix_args(first_arg, args, arg_base);
        self.emit_packed_tail(&args[args.len() - 1], helper_reg, tail_reg);
        self.emit_direct_call(
            helper_reg,
            undef_reg,
            arg_base,
            (prefix_len + 1) as u16,
            out_arr_reg,
            false,
        );
        self.fn_mut().next_reg = saved;
    }

    fn emit_packed_prefix_args(
        &mut self,
        first_arg: Option<Register>,
        args: &[Expr],
        arg_base: Register,
    ) -> u16 {
        let mut cursor = 0_u16;
        if let Some(recv) = first_arg {
            self.fn_mut().emit(Op::Move, arg_base, recv, 0, 0);
            cursor += 1;
        }
        for arg in &args[..args.len() - 1] {
            self.compile_expr_single(arg, arg_base + cursor);
            cursor += 1;
        }
        cursor
    }

    fn emit_packed_tail(&mut self, last: &Expr, helper_reg: Register, tail_reg: Register) {
        let helper_name = if matches!(last, Expr::Vararg(_)) {
            HELPER_PACK_SPREAD
        } else {
            HELPER_PACK_TAIL
        };
        self.emit_load_helper(helper_name, helper_reg);
        match last {
            Expr::Call(call) => self.compile_call_expr(call, tail_reg, false),
            Expr::Vararg(_) => self.emit_load_vararg_slot(tail_reg),
            _ => unreachable!("has_trailing_multival checked"),
        }
    }

    pub(super) fn compile_return_stmt(&mut self, values: &[Expr], allow_ptc: bool) {
        if values.len() == 1 && !values[0].is_multival() {
            let r = self.fn_mut().alloc_reg();
            self.compile_expr_single(&values[0], r);
            self.fn_mut().emit(Op::Return, r, 0, 0, 0);
            return;
        }
        if values.len() == 1 && allow_ptc && let Expr::Call(call) = &values[0] {
            let r = self.fn_mut().alloc_reg();
            self.compile_call_expr(call, r, true);
            return;
        }
        self.compile_multi_return(values);
    }

    fn compile_multi_return(&mut self, values: &[Expr]) {
        let saved = self.fn_mut().next_reg;
        let helper_reg = self.fn_mut().alloc_reg();
        let undef_reg = self.fn_mut().alloc_reg();
        let cu = self.prog.const_undefined();
        self.fn_mut().emit(Op::LoadConst, undef_reg, 0, 0, cu);
        if values.is_empty() {
            self.emit_load_helper(HELPER_RET, helper_reg);
            self.emit_direct_call(helper_reg, undef_reg, 0, 0, 0, true);
            self.fn_mut().next_reg = saved;
            return;
        }
        let arg_base = self.fn_mut().alloc_regs(values.len() as u16);
        self.emit_multi_return_args(values, helper_reg, arg_base);
        self.emit_direct_call(
            helper_reg,
            undef_reg,
            arg_base,
            values.len() as u16,
            0,
            true,
        );
        self.fn_mut().next_reg = saved;
    }

    fn emit_multi_return_args(&mut self, values: &[Expr], helper_reg: Register, arg_base: Register) {
        let tail_multival = values.last().is_some_and(Expr::is_multival);
        let limit = if tail_multival { values.len() - 1 } else { values.len() };
        for (i, expr) in values[..limit].iter().enumerate() {
            self.compile_expr_single(expr, arg_base + i as u16);
        }
        if !tail_multival {
            self.emit_load_helper(HELPER_RET, helper_reg);
        } else if matches!(values.last(), Some(Expr::Vararg(_))) {
            self.emit_load_helper(HELPER_RET_SPREAD, helper_reg);
            self.emit_load_vararg_slot(arg_base + limit as u16);
        } else {
            self.emit_load_helper(HELPER_RET_TAIL, helper_reg);
            let Some(Expr::Call(call)) = values.last() else {
                unreachable!("multival is Call or Vararg");
            };
            self.compile_call_expr(call, arg_base + limit as u16, false);
        }
    }

    pub(super) fn emit_direct_call(
        &mut self,
        callee_reg: Register,
        this_reg: Register,
        base: Register,
        count: u16,
        dst: Register,
        tail: bool,
    ) -> usize {
        let target_dst = if tail { dst | RETURN_REGISTER } else { dst };
        let imm = ImmediateLayout::call_immediate(base, count, false, false);
        self.fn_mut()
            .emit(Op::Call, target_dst, callee_reg, this_reg, imm)
    }

    pub(super) fn emit_load_helper(&mut self, name: &'static str, dst: Register) {
        let idx = super::scope::HELPER_NAMES
            .iter()
            .position(|&h| h == name)
            .expect("registered compiler helper");
        let atom = match self.fn_mut().helper_atoms[idx] {
            Some(atom) => atom,
            None => {
                let atom = self.prog.intern(name);
                self.fn_mut().helper_atoms[idx] = Some(atom);
                atom
            }
        };
        let site = self.prog.next_cache_site();
        self.fn_mut().emit(Op::LoadName, dst, 0, site, atom);
    }

    pub(super) fn emit_load_vararg_slot(&mut self, dst: Register) {
        if let Some(slot) = self.fn_mut().rest_slot {
            self.fn_mut().emit(Op::LoadLocal, dst, 0, 0, u32::from(slot));
        } else {
            self.fn_mut().emit(Op::MakeArray, dst, 0, 0, 0);
        }
    }
}

pub(super) fn has_trailing_multival(exprs: &[Expr]) -> bool {
    exprs.last().is_some_and(Expr::is_multival)
}
