//! Function call, method call, CallArray, and multi-return tail emission.

use super::Compiler;
use super::scope::{
    HELPER_PACK_SPREAD, HELPER_PACK_TAIL, HELPER_RET, HELPER_RET_SPREAD, HELPER_RET_TAIL,
};
use crate::ast::{CallExpr, Expr};
use quench_runtime::bytecode::{
    CallResult, RETURN_MODE_EMPTY, RETURN_MODE_PRESERVE_MULTI, RETURN_MODE_SINGLE, Register, Window,
};
use quench_runtime::bytecode::{Emit as _, Operations as _};

/// A call's result: the caller's own return for a tail call, else `dst`.
fn call_result(dst: Register, tail: bool) -> CallResult {
    if tail {
        CallResult::Returned(dst)
    } else {
        CallResult::To(dst)
    }
}

impl Compiler {
    pub(super) fn compile_call_expr(&mut self, call: &CallExpr, dst: Register, tail: bool) {
        if let Some(method_name) = &call.method {
            self.compile_method_call(call, method_name, dst, tail);
            return;
        }
        let saved = self.fn_mut().next_reg;
        let callee_reg = self.fn_mut().alloc_reg();
        let this_reg = self.fn_mut().alloc_reg();
        self.compile_expr_single(&call.callee, callee_reg);
        let cu = self.prog.const_undefined();
        self.fn_mut().code.emit_load_const(this_reg, cu);
        self.finish_dynamic_call(callee_reg, this_reg, None, call, dst, tail);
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
        self.fn_mut()
            .code
            .get_field(callee_reg, recv_reg, site, atom);
        let cu = self.prog.const_undefined();
        self.fn_mut().code.emit_load_const(this_reg, cu);
        self.finish_dynamic_call(callee_reg, this_reg, Some(recv_reg), call, dst, tail);
        self.fn_mut().next_reg = saved;
    }

    fn finish_dynamic_call(
        &mut self,
        callee_reg: Register,
        this_reg: Register,
        first_arg: Option<Register>,
        call: &CallExpr,
        dst: Register,
        tail: bool,
    ) {
        let args = &call.args;
        let span_offset = call.span.offset;
        let prefix_count = args.len() + usize::from(first_arg.is_some());
        if has_trailing_multival(args) {
            let arr_reg = self.fn_mut().alloc_reg();
            self.build_packed_call_args(first_arg, args, arr_reg);
            let call_pc = self.fn_mut().code.call_spread(
                call_result(dst, tail),
                callee_reg,
                this_reg,
                arr_reg,
            );
            self.fn_mut().record_pc_offset(call_pc, span_offset);
            return;
        }
        let base = self.fn_mut().alloc_regs(prefix_count as u16);
        let empty_first_object = first_arg.is_none()
            && super::tables::is_setmetatable_name(&call.callee)
            && args.first().is_some_and(super::tables::is_empty_table_expr);
        self.compile_direct_call_args(first_arg, args, base, empty_first_object);
        let call_pc = self.emit_direct_call(callee_reg, this_reg, base, prefix_count as u16, dst, tail);
        self.fn_mut().record_pc_offset(call_pc, span_offset);
    }

    fn compile_direct_call_args(
        &mut self,
        first_arg: Option<Register>,
        args: &[Expr],
        base: Register,
        empty_first_object: bool,
    ) {
        let mut idx = 0_u16;
        if let Some(recv) = first_arg {
            self.fn_mut().code.emit_move(base, recv);
            idx += 1;
        }
        for (arg_idx, arg) in args.iter().enumerate() {
            if arg_idx == 0 && empty_first_object {
                self.fn_mut().code.emit_make_object(base + idx);
            } else {
                self.compile_expr_single(arg, base + idx);
            }
            idx += 1;
        }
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
        self.fn_mut().code.emit_load_const(undef_reg, cu);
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
            self.fn_mut().code.emit_move(arg_base, recv);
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
            self.fn_mut().code.emit_return(r, RETURN_MODE_SINGLE);
            return;
        }
        if values.len() == 1
            && allow_ptc
            && let Expr::Call(call) = &values[0]
        {
            let r = self.fn_mut().alloc_reg();
            self.compile_call_expr(call, r, true);
            return;
        }
        self.compile_multi_return(values);
    }

    fn compile_multi_return(&mut self, values: &[Expr]) {
        if values.is_empty() {
            self.fn_mut().code.emit_return(0, RETURN_MODE_EMPTY);
            return;
        }
        let saved = self.fn_mut().next_reg;
        let helper_reg = self.fn_mut().alloc_reg();
        let undef_reg = self.fn_mut().alloc_reg();
        let cu = self.prog.const_undefined();
        self.fn_mut().code.emit_load_const(undef_reg, cu);
        let arg_base = self.fn_mut().alloc_regs(values.len() as u16);
        self.emit_multi_return_args(values, helper_reg, arg_base);
        let ret_reg = self.fn_mut().alloc_reg();
        self.emit_direct_call(
            helper_reg,
            undef_reg,
            arg_base,
            values.len() as u16,
            ret_reg,
            false,
        );
        self.fn_mut()
            .code
            .emit_return(ret_reg, RETURN_MODE_PRESERVE_MULTI);
        self.fn_mut().next_reg = saved;
    }

    fn emit_multi_return_args(
        &mut self,
        values: &[Expr],
        helper_reg: Register,
        arg_base: Register,
    ) {
        let tail_multival = values.last().is_some_and(Expr::is_multival);
        let limit = if tail_multival {
            values.len() - 1
        } else {
            values.len()
        };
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
        self.fn_mut().code.call(
            call_result(dst, tail),
            callee_reg,
            this_reg,
            Window { base, count },
        )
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
        self.fn_mut().code.emit_load_name(dst, site, atom);
    }

    pub(super) fn emit_load_vararg_slot(&mut self, dst: Register) {
        if let Some(slot) = self.fn_mut().rest_slot {
            self.fn_mut()
                .code
                .emit_load_local(dst, 0, 0, u32::from(slot));
        } else {
            self.fn_mut().code.emit_make_array(dst, 0, 0, 0);
        }
    }
}

pub(super) fn has_trailing_multival(exprs: &[Expr]) -> bool {
    exprs.last().is_some_and(Expr::is_multival)
}
