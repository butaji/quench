//! Lua 5.4 `while` and `repeat..until` loop compilation.

use super::Compiler;
use super::scope::ScopeKind;
use super::stmt::Flow;
use crate::ast::{Block, Expr};
use quench_runtime::bytecode::{ConditionCompiler, ConditionExits, Emit as _, Operations as _, Pc};

impl Compiler {
    pub(super) fn compile_while(&mut self, cond: &Expr, body: &Block) {
        let loop_idx = self.push_loop();
        let head = self.fn_mut().code.pc();
        let j_exit = self.condition_exits(cond, false);

        self.push_scope(ScopeKind::Loop);
        let body_scope = self.fn_mut().scopes.len() - 1;
        let flow = self.compile_block_stmts(&body.stmts);
        self.close_loop_body(flow, body_scope, head);
        self.exit_loop(loop_idx, &j_exit);
    }

    pub(super) fn compile_repeat(&mut self, body: &Block, cond: &Expr) {
        let loop_idx = self.push_loop();
        let head = self.fn_mut().code.pc();
        self.push_scope(ScopeKind::Loop);
        let body_scope = self.fn_mut().scopes.len() - 1;
        if self.compile_block_stmts(&body.stmts) == Flow::Ends {
            self.pop_scope_unwind_only();
            let end = self.fn_mut().code.pc();
            self.pop_loop(loop_idx, end);
            return;
        }
        // The condition sees the iteration's locals. When leaving the scope
        // runs guest code, save its result before closing, then branch on it.
        let mut exits = ConditionExits::new();
        let saved = if self.fn_mut().scopes[body_scope].close_slots.is_empty() {
            exits = self.condition_exits(cond, true);
            None
        } else {
            let reg = self.fn_mut().alloc_reg();
            self.compile_expr_single(cond, reg);
            Some(reg)
        };
        let plan = self.fn_mut().record_loop_clone(body_scope);
        self.pop_scope();
        if let Some(reg) = saved {
            exits.push(
                self.fn_mut()
                    .code
                    .jump_if(reg, super::expr::LUA_TRUTH_FLAG, true, Pc::UNPATCHED),
            );
        }
        if let Some(plan) = plan {
            self.fn_mut().code.emit_clone_env(plan);
        }
        self.fn_mut().code.jump(head);
        self.exit_loop(loop_idx, &exits);
    }

    /// Ends a loop body opened in scope `body_scope` that loops back to `head`: a body that can
    /// fall through clones its per-iteration environment, closes its scope and jumps back; one
    /// that cannot only unwinds its scope.
    pub(super) fn close_loop_body(&mut self, flow: Flow, body_scope: usize, head: Pc) {
        if flow == Flow::Ends {
            self.pop_scope_unwind_only();
            return;
        }
        if let Some(plan) = self.fn_mut().record_loop_clone(body_scope) {
            self.fn_mut().code.emit_clone_env(plan);
        }
        self.pop_scope();
        self.fn_mut().code.jump(head);
    }

    /// Ends loop `loop_idx` here, where its exit jumps land.
    pub(super) fn exit_loop(&mut self, loop_idx: usize, exits: &[Pc]) {
        let end_pc = self.fn_mut().code.pc();
        self.patch_exits(exits);
        self.pop_loop(loop_idx, end_pc);
    }
}
