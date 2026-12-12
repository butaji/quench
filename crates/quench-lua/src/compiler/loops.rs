//! Lua 5.4 `while` and `repeat..until` loop compilation.

use super::Compiler;
use crate::ast::{Block, Expr};
use quench_runtime::bytecode::{Emit as _, Operations as _, Pc};

impl Compiler {
    pub(super) fn compile_while(&mut self, cond: &Expr, body: &Block) {
        let loop_idx = self.push_loop();
        let head = self.fn_mut().code.pc();
        let mut exit_jumps = Vec::new();
        self.emit_branch(false, cond, &mut exit_jumps);

        self.push_scope(true);
        let body_scope = self.fn_mut().scopes.len() - 1;
        let terminated = self.compile_block_stmts(&body.stmts);
        self.close_loop_body(terminated, body_scope, head);
        let end_pc = self.fn_mut().code.pc();
        self.patch_all(&exit_jumps, end_pc);
        self.pop_loop(loop_idx, end_pc);
    }

    pub(super) fn compile_repeat(&mut self, body: &Block, cond: &Expr) {
        let loop_idx = self.push_loop();
        let head = self.fn_mut().code.pc();
        self.push_scope(true);
        let body_scope = self.fn_mut().scopes.len() - 1;
        let terminated = self.compile_block_stmts(&body.stmts);
        if !terminated {
            let close_slots = self.fn_mut().scopes[body_scope].close_slots.clone();
            let mut exit_jumps = Vec::new();
            if close_slots.is_empty() {
                self.emit_branch(true, cond, &mut exit_jumps);
            } else {
                let cond_reg = self.fn_mut().alloc_reg();
                self.compile_expr_single(cond, cond_reg);
                let close_rev: Vec<u16> = close_slots.iter().copied().rev().collect();
                self.emit_close_list(&close_rev);
                exit_jumps.push(self.emit_jump_true(cond_reg, 0));
                self.fn_mut().next_reg = cond_reg;
            }
            if let Some(plan) = self.fn_mut().record_loop_clone(body_scope) {
                self.fn_mut().code.emit_clone_env(plan);
            }
            self.fn_mut().code.jump(head);
            self.pop_scope_unwind_only();
            let exit_pc = self.fn_mut().code.pc();
            self.patch_all(&exit_jumps, exit_pc);
            self.pop_loop(loop_idx, exit_pc);
        } else {
            let exit_pc = self.fn_mut().code.pc();
            self.pop_scope_unwind_only();
            self.pop_loop(loop_idx, exit_pc);
        }
    }

    /// Ends a loop body opened in scope `body_scope` that loops back to `head`: a body that can
    /// fall through clones its per-iteration environment, closes its scope and jumps back; one
    /// that cannot only unwinds its scope.
    pub(super) fn close_loop_body(&mut self, terminated: bool, body_scope: usize, head: Pc) {
        if terminated {
            self.pop_scope_unwind_only();
            return;
        }
        if let Some(plan) = self.fn_mut().record_loop_clone(body_scope) {
            self.fn_mut().code.emit_clone_env(plan);
        }
        self.pop_scope();
        self.fn_mut().code.jump(head);
    }

    /// Ends loop `loop_idx` here, where its exit jump `j_exit` lands.
    pub(super) fn exit_loop(&mut self, loop_idx: usize, j_exit: Pc) {
        let end_pc = self.fn_mut().code.pc();
        self.fn_mut().code.patch_jump(j_exit, end_pc);
        self.pop_loop(loop_idx, end_pc);
    }
}
