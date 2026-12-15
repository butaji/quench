//! Lua 5.4 counted numeric `for` loops as the two counted-loop rows (`CountedLoopPrep`, `CountedLoopStep`).
//! The window holds the counter, limit, step, remaining count and mode; the rows run the loop's preparation
//! and step, so the body is compiled once with no helper call.

use super::Compiler;
use super::loops_num_scan::static_range;
use super::scope::{ScopeKind, VarStorage};
use super::stmt::Flow;
use crate::ast::{Block, Expr};
use quench_runtime::bytecode::{Emit as _, Pc, Register};

/// The window's registers: counter, limit, step, remaining count and mode.
const LOOP_WINDOW_REGISTERS: u16 = 5;
/// The window offset of the step, which the compiler stores after the start and the limit.
const LOOP_STEP_OFFSET: u16 = 2;

impl Compiler {
    pub(super) fn compile_for_num(
        &mut self,
        var: &str,
        start: &Expr,
        stop: &Expr,
        step: Option<&Expr>,
        body: &Block,
    ) {
        self.push_scope(ScopeKind::Block);
        let window = self.fn_mut().alloc_regs(LOOP_WINDOW_REGISTERS);
        self.compile_expr_single(start, window);
        self.compile_expr_single(stop, window.offset(1));
        self.compile_loop_step(step, window.offset(LOOP_STEP_OFFSET));
        let is_static = static_range(start, stop, step);
        let prep = self
            .fn_mut()
            .code
            .emit_counted_loop_prep(window, u16::from(is_static), 0);
        let visible = self.fn_mut().alloc_reg();
        self.fn_mut().code.emit_move(visible, window);
        let loop_idx = self.push_loop();
        let head = self.fn_mut().code.pc();
        self.compile_counted_body(var, visible, window, body, head);
        let end_pc = self.fn_mut().code.pc();
        self.fn_mut().code.patch_jump(prep, end_pc);
        self.pop_loop(loop_idx, end_pc);
        self.pop_scope();
    }

    /// The step expression into `dst`, or the constant one where the loop has none.
    fn compile_loop_step(&mut self, step: Option<&Expr>, dst: Register) {
        match step {
            Some(expr) => self.compile_expr_single(expr, dst),
            None => {
                let one = self.prog.const_exact_int(1);
                self.fn_mut().code.emit_load_const(dst, one);
            }
        }
    }

    /// The body of a counted loop: the loop variable bound to the visible register, then the step at the end of
    /// the body, which jumps back to `head` where the loop runs on. A body that terminates has no step.
    fn compile_counted_body(
        &mut self,
        var: &str,
        visible: Register,
        window: Register,
        body: &Block,
        head: Pc,
    ) {
        self.push_scope(ScopeKind::Loop);
        let body_scope = self.fn_mut().scopes.len() - 1;
        if self.fn_mut().is_captured(var) {
            let storage = self.fn_mut().alloc_var_storage(var, false);
            self.fn_mut().push_var(var.to_owned(), storage, true);
            self.store_reg_to_storage(storage, visible);
        } else {
            self.fn_mut()
                .push_var(var.to_owned(), VarStorage::Reg(visible), true);
        }
        if self.compile_block_stmts(&body.stmts) == Flow::Ends {
            self.pop_scope_unwind_only();
            return;
        }
        if let Some(plan) = self.fn_mut().record_loop_clone(body_scope) {
            self.fn_mut().code.emit_clone_env(plan);
        }
        self.pop_scope();
        self.fn_mut()
            .code
            .emit_counted_loop_step(visible, window, usize::from(head) as u32);
    }
}
