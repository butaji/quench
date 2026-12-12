//! Scope management, `<close>` unwinding helpers, and `goto`/label tracking.

use super::Compiler;
use super::scope::{HELPER_CLOSE_VAR, LabelDef, PendingGoto};
use crate::ast::Span;
use quench_runtime::bytecode::{Emit as _, Operations as _};
use quench_runtime::bytecode::{Pc, Register};

const CLOSE_VAR_ARG_COUNT: u16 = 2;

impl Compiler {
    pub(super) fn push_scope(&mut self, loop_scope: bool) {
        self.fn_mut().push_scope(loop_scope);
    }

    pub(super) fn pop_scope(&mut self) {
        let end_pc = self.fn_mut().code.pc();
        self.pop_scope_with_end(end_pc);
    }

    pub(super) fn pop_scope_with_end(&mut self, end_pc: Pc) {
        let scope = self.fn_mut().scopes.pop().expect("balanced scopes");
        if !scope.close_slots.is_empty() {
            let close_rev: Vec<u16> = scope.close_slots.iter().copied().rev().collect();
            self.emit_close_list(&close_rev);
            let normal_done = self.fn_mut().code.jump(0);
            self.emit_close_unwind(&scope.close_slots, &scope.close_try_starts, end_pc);
            let after = self.fn_mut().code.pc();
            self.fn_mut().code.patch_jump(normal_done, after);
        }
        if !self.fn_mut().has_gotos {
            self.fn_mut().next_reg = scope.saved_next_reg;
        }
    }

    pub(super) fn pop_scope_unwind_only(&mut self) {
        let scope = self.fn_mut().scopes.pop().expect("balanced scopes");
        if !scope.close_slots.is_empty() {
            let end_pc = self.fn_mut().code.pc();
            self.emit_close_unwind(&scope.close_slots, &scope.close_try_starts, end_pc);
        }
        if !self.fn_mut().has_gotos {
            self.fn_mut().next_reg = scope.saved_next_reg;
        }
    }

    pub(super) fn close_root_scope(&mut self, terminated: bool) {
        let close_slots = std::mem::take(&mut self.fn_mut().scopes[0].close_slots);
        let starts = std::mem::take(&mut self.fn_mut().scopes[0].close_try_starts);
        if close_slots.is_empty() {
            return;
        }
        let end_pc = self.fn_mut().code.pc();
        if !terminated {
            let close_rev: Vec<u16> = close_slots.iter().copied().rev().collect();
            self.emit_close_list(&close_rev);
            let normal_done = self.fn_mut().code.jump(0);
            self.emit_close_unwind(&close_slots, &starts, end_pc);
            let after = self.fn_mut().code.pc();
            self.fn_mut().code.patch_jump(normal_done, after);
        } else {
            self.emit_close_unwind(&close_slots, &starts, end_pc);
        }
    }

    fn emit_close_unwind(&mut self, slots: &[u16], starts: &[u32], end_pc: Pc) {
        let mut cur_end = end_pc;
        for (&slot, &start) in slots.iter().zip(starts.iter()).rev() {
            let target = self.fn_mut().code.pc();
            let err_reg = self.fn_mut().alloc_reg();
            self.emit_close_var_call(slot, err_reg);
            self.fn_mut().code.emit_throw(err_reg);
            self.fn_mut().push_catch_handler(
                start,
                cur_end.max(start as Pc) as u32,
                target as u32,
                err_reg,
            );
            self.fn_mut().next_reg = err_reg;
            cur_end = self.fn_mut().code.pc();
        }
    }

    pub(super) fn emit_close_list(&mut self, slots: &[u16]) {
        if slots.is_empty() {
            return;
        }
        let saved = self.fn_mut().next_reg;
        let undef = self.fn_mut().alloc_reg();
        let cu = self.prog.const_undefined();
        self.fn_mut().code.emit_load_const(undef, cu);
        for &slot in slots {
            self.emit_close_var_call(slot, undef);
        }
        self.fn_mut().next_reg = saved;
    }

    fn emit_close_var_call(&mut self, slot: u16, err_reg: Register) {
        let saved = self.fn_mut().next_reg;
        let helper = self.fn_mut().alloc_reg();
        let undef = self.fn_mut().alloc_reg();
        let args = self.fn_mut().alloc_regs(CLOSE_VAR_ARG_COUNT);
        let out = self.fn_mut().alloc_reg();
        self.emit_load_helper(HELPER_CLOSE_VAR, helper);
        let cu = self.prog.const_undefined();
        self.fn_mut().code.emit_load_const(undef, cu);
        self.fn_mut()
            .code
            .emit_load_local(args, 0, 0, u32::from(slot));
        self.fn_mut().code.emit_move(args + 1, err_reg);
        self.emit_direct_call(helper, undef, args, CLOSE_VAR_ARG_COUNT, out, false);
        self.fn_mut().next_reg = saved;
    }

    pub(super) fn record_label(&mut self, name: &str, span: Span) -> Result<(), String> {
        let pc = self.fn_mut().code.pc();
        let scope_path = self.fn_mut().scope_path();
        let active_var_count = self.fn_mut().active_var_count();
        let close_slots_len = self.fn_mut().close_slots_above(0).len();
        for (existing, def) in &self.fn_mut().labels {
            if existing == name && def.scope_path == scope_path {
                return Err(format!(
                    "{}:{}: label '{name}' already defined",
                    span.line, span.col
                ));
            }
        }
        self.fn_mut().labels.push((
            name.to_owned(),
            LabelDef {
                pc: pc as u32,
                scope_path,
                active_var_count,
                close_slots_len,
            },
        ));
        Ok(())
    }

    pub(super) fn record_goto(&mut self, name: &str, span: Span) -> Result<(), String> {
        let scope_path = self.fn_mut().scope_path();
        let active_var_count = self.fn_mut().active_var_count();
        let close_slots_at_goto = self.fn_mut().close_slots_above(0);
        let jump_pc = self.fn_mut().code.jump(0);
        self.fn_mut().pending_gotos.push(PendingGoto {
            jump_pc,
            name: name.to_owned(),
            scope_path,
            active_var_count,
            close_slots_at_goto,
            span,
        });
        Ok(())
    }
}
