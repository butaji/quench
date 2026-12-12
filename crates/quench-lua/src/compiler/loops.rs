//! Lua 5.4 `while` and `repeat..until` loop compilation.

use super::Compiler;
use crate::ast::{Block, Expr};
use quench_runtime::bytecode::{Emit as _, Operations as _};

impl Compiler {
    pub(super) fn compile_while(&mut self, cond: &Expr, body: &Block) {
        let loop_idx = self.push_loop();
        let head = self.fn_mut().code.pc();
        let j_exit = self.emit_cond_jump_false(cond, 0);

        self.push_scope(true);
        let body_scope = self.fn_mut().scopes.len() - 1;
        let terminated = self.compile_block_stmts(&body.stmts);
        if !terminated {
            if let Some(plan) = self.fn_mut().record_loop_clone(body_scope) {
                self.fn_mut().code.emit_clone_env(plan);
            }
            self.pop_scope();
            self.fn_mut().code.jump(head);
        } else {
            self.pop_scope_unwind_only();
        }
        let end_pc = self.fn_mut().code.pc();
        self.fn_mut().code.patch_jump(j_exit, end_pc);
        self.pop_loop(loop_idx, end_pc);
    }

    pub(super) fn compile_repeat(&mut self, body: &Block, cond: &Expr) {
        let loop_idx = self.push_loop();
        let head = self.fn_mut().code.pc();
        self.push_scope(true);
        let body_scope = self.fn_mut().scopes.len() - 1;
        let terminated = self.compile_block_stmts(&body.stmts);
        if !terminated {
            let cond_reg = self.fn_mut().alloc_reg();
            self.compile_expr_single(cond, cond_reg);
            let close_slots = self.fn_mut().scopes[body_scope].close_slots.clone();
            self.emit_close_list(&close_slots);
            let j_exit = self.emit_jump_true(cond_reg, 0);
            self.fn_mut().next_reg = cond_reg;
            let cont_pc = self.fn_mut().code.pc();
            if let Some(plan) = self.fn_mut().record_loop_clone(body_scope) {
                self.fn_mut().code.emit_clone_env(plan);
            }
            self.fn_mut().code.jump(head);
            let exit_pc = self.fn_mut().code.pc();
            self.fn_mut().code.patch_jump(j_exit, exit_pc);
            self.pop_scope_with_end(cont_pc);
            self.pop_loop(loop_idx, exit_pc);
        } else {
            let exit_pc = self.fn_mut().code.pc();
            self.pop_scope_unwind_only();
            self.pop_loop(loop_idx, exit_pc);
        }
    }
}
