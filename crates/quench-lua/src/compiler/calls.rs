//! Function call, method call, CallArray, and multi-return tail emission.

use super::Compiler;
use super::scope::{
    HELPER_PACK_SPREAD, HELPER_PACK_TAIL, HELPER_RET, HELPER_RET_SPREAD, HELPER_RET_TAIL,
};
use crate::ast::{CallExpr, Expr};
use quench_runtime::bytecode::{CallResult, RETURN_NO_VALUES, RETURN_ONE_VALUE, Register, Window};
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
        let saved = self.fn_mut().next_reg;
        let (callee, this, args) = self.call_target(call);
        let result = call_result(dst, tail);
        let pc = if has_trailing_multival(&call.args) {
            let array = self.fn_mut().alloc_reg();
            self.emit_open_values(args, &call.args, this, CallResult::To(array));
            self.fn_mut().code.call_spread(result, callee, this, array)
        } else {
            self.emit_arguments(args, &call.args);
            self.fn_mut().code.call(result, callee, this, args)
        };
        self.fn_mut().record_pc_offset(pc, call.span.offset);
        self.fn_mut().next_reg = saved;
    }

    /// Evaluate the receiver once into the first argument before lookup can run guest code.
    /// A plain callee can stay in an uncaptured local. Captured bindings are read into
    /// temporaries by compile_expr_to_reg before any argument can reassign them.
    fn call_target(&mut self, call: &CallExpr) -> (Register, Register, Window) {
        let callee = if call.method.is_some() {
            self.fn_mut().alloc_reg()
        } else {
            self.compile_literal_chunk(call);
            self.compile_expr_to_reg(&call.callee)
        };
        let this = self.fn_mut().undefined_register();
        let args = self.argument_window(call.args.len() + usize::from(call.method.is_some()));
        if let Some(method) = &call.method {
            self.compile_expr_single(&call.callee, args.base);
            let atom = self.prog.intern(method);
            let site = self.prog.next_cache_site();
            self.fn_mut().code.get_field(callee, args.base, site, atom);
        }
        (callee, this, args)
    }

    fn argument_window(&mut self, count: usize) -> Window {
        let count = count as u16;
        Window {
            base: self.fn_mut().alloc_regs(count),
            count,
        }
    }

    /// The explicit arguments fill the suffix after any implicit receiver.
    fn emit_arguments(&mut self, window: Window, args: &[Expr]) {
        let first = window.base + window.count - args.len() as u16;
        for (reg, arg) in (first..).zip(args) {
            self.compile_expr_single(arg, reg);
        }
    }

    /// A trailing call or vararg expands in place. The same input window supplies
    /// either a packed argument array or the caller's own multiple results.
    fn emit_open_values(
        &mut self,
        window: Window,
        values: &[Expr],
        this: Register,
        result: CallResult,
    ) {
        let (last, prefix) = values.split_last().expect("a multivalue tail");
        let fixed = Window {
            count: window.count - 1,
            ..window
        };
        self.emit_arguments(fixed, prefix);
        let tail = fixed.base + fixed.count;
        let helper = self.fn_mut().alloc_reg();
        let (spread, call_tail) = match result {
            CallResult::To(_) => (HELPER_PACK_SPREAD, HELPER_PACK_TAIL),
            CallResult::Returned(_) => (HELPER_RET_SPREAD, HELPER_RET_TAIL),
        };
        match last {
            Expr::Call(call) => {
                self.emit_load_helper(call_tail, helper);
                self.compile_call_expr(call, tail, false);
            }
            Expr::Vararg(_) => {
                self.emit_load_helper(spread, helper);
                self.emit_load_vararg_slot(tail);
            }
            Expr::Nil(..)
            | Expr::Bool(..)
            | Expr::Int(..)
            | Expr::Float(..)
            | Expr::Str(..)
            | Expr::Name(..)
            | Expr::Paren(..)
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Table { .. }
            | Expr::Function(..)
            | Expr::Field { .. }
            | Expr::Index { .. } => unreachable!("has_trailing_multival checked"),
        }
        self.fn_mut().code.call(result, helper, this, window);
    }

    pub(super) fn compile_return_stmt(&mut self, values: &[Expr], close: &[u16]) {
        let saved = self.fn_mut().next_reg;
        match values {
            [Expr::Call(call)] if close.is_empty() => {
                let dst = self.fn_mut().alloc_reg();
                self.compile_call_expr(call, dst, true);
            }
            [value] if !value.is_multival() => {
                let reg = self.compile_expr_to_reg(value);
                self.emit_close_list(close);
                self.fn_mut().code.emit_return(reg, RETURN_ONE_VALUE);
            }
            _ => self.compile_multi_return(values, close),
        }
        self.fn_mut().next_reg = saved;
    }

    /// Evaluate each result before closing locals. Fixed results already occupy
    /// their final window. Only an open tail needs packing across the close calls.
    fn compile_multi_return(&mut self, values: &[Expr], close: &[u16]) {
        let this = self.fn_mut().undefined_register();
        if values.is_empty() {
            self.emit_close_list(close);
            self.fn_mut().code.emit_return(this, RETURN_NO_VALUES);
            return;
        }
        let result = CallResult::Returned(0);
        let open = has_trailing_multival(values);
        let window = self.argument_window(values.len());
        if open && close.is_empty() {
            self.emit_open_values(window, values, this, result);
            return;
        }
        let (helper_name, args) = if open {
            let array = self.argument_window(1);
            self.emit_open_values(window, values, this, CallResult::To(array.base));
            (HELPER_RET_SPREAD, array)
        } else {
            self.emit_arguments(window, values);
            (HELPER_RET, window)
        };
        self.emit_close_list(close);
        let helper = self.fn_mut().alloc_reg();
        self.emit_load_helper(helper_name, helper);
        self.fn_mut().code.call(result, helper, this, args);
    }

    pub(super) fn emit_direct_call(
        &mut self,
        callee_reg: Register,
        base: Register,
        count: u16,
        dst: Register,
        tail: bool,
    ) -> usize {
        let this_reg = self.fn_mut().undefined_register();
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
