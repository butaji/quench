//! Generic `for..in` iterator loop and loop break-stack compilation.

use super::Compiler;
use super::scope::{HELPER_TAKE_EXTRA, LoopFrame};
use crate::ast::{Block, Expr};
use quench_runtime::bytecode::{Op, Operand};
use quench_runtime::vm::operations::BINARY_OP_VALUE_EQUAL;

const FOR_IN_ARG_COUNT: u16 = 2;

impl Compiler {
    pub(super) fn compile_for_in(&mut self, vars: &[String], iters: &[Expr], body: &Block) {
        self.push_scope(false);
        let (fn_slot, state_slot, ctrl_slot, close_slot) = (
            self.fn_mut().alloc_local(),
            self.fn_mut().alloc_local(),
            self.fn_mut().alloc_local(),
            self.fn_mut().declare_var(String::new(), true, None),
        );
        self.compile_local_assign_into(&[fn_slot, state_slot, ctrl_slot, close_slot], iters);
        self.fn_mut().mark_close_slot(close_slot);
        let (loop_idx, head) = (self.push_loop(), self.fn_mut().current_pc());
        self.push_scope(true);
        let body_scope = self.fn_mut().scopes.len() - 1;
        let var_slots: Vec<u16> = vars
            .iter()
            .map(|v| self.fn_mut().declare_var(v.clone(), false, None))
            .collect();
        self.invoke_for_in_iter((fn_slot, state_slot, ctrl_slot), &var_slots);
        let j_exit = self.emit_for_in_nil_check(var_slots[0], ctrl_slot);
        let terminated = self.compile_block_stmts(&body.stmts);
        if !terminated {
            if let Some(plan) = self.fn_mut().record_loop_clone(body_scope) {
                self.fn_mut().emit(Op::CloneEnv, 0, 0, 0, plan);
            }
            self.pop_scope();
            self.fn_mut().emit(Op::Jump, 0, 0, 0, head);
        } else {
            self.pop_scope_unwind_only();
        }
        let end_pc = self.fn_mut().current_pc();
        self.fn_mut().patch_jump(j_exit, end_pc);
        self.pop_loop(loop_idx, end_pc);
        self.pop_scope();
    }

    fn emit_for_in_nil_check(&mut self, first_var_slot: u16, ctrl_slot: u16) -> usize {
        let saved = self.fn_mut().next_reg;
        let v1 = self.fn_mut().alloc_reg();
        let nil_r = self.fn_mut().alloc_reg();
        let cmp = self.fn_mut().alloc_reg();
        self.fn_mut().emit(Op::LoadLocal, v1, 0, 0, u32::from(first_var_slot));
        let cu = self.prog.const_undefined();
        self.fn_mut().emit(Op::LoadConst, nil_r, 0, 0, cu);
        self.fn_mut().emit(
            Op::Binary,
            cmp,
            Operand::register(v1).0,
            Operand::register(nil_r).0,
            BINARY_OP_VALUE_EQUAL,
        );
        let j_exit = self.emit_jump_true(cmp, 0);
        self.fn_mut().emit(Op::StoreLocal, v1, 0, 0, u32::from(ctrl_slot));
        self.fn_mut().next_reg = saved;
        j_exit
    }

    fn invoke_for_in_iter(&mut self, state: (u16, u16, u16), var_slots: &[u16]) {
        let saved = self.fn_mut().next_reg;
        let callee = self.fn_mut().alloc_reg();
        let undef = self.fn_mut().alloc_reg();
        let args = self.fn_mut().alloc_regs(FOR_IN_ARG_COUNT);
        let first = self.fn_mut().alloc_reg();
        let take_h = self.fn_mut().alloc_reg();
        let extra = self.fn_mut().alloc_reg();
        self.fn_mut().emit(Op::LoadLocal, callee, 0, 0, u32::from(state.0));
        let cu = self.prog.const_undefined();
        self.fn_mut().emit(Op::LoadConst, undef, 0, 0, cu);
        self.fn_mut().emit(Op::LoadLocal, args, 0, 0, u32::from(state.1));
        self.fn_mut().emit(Op::LoadLocal, args + 1, 0, 0, u32::from(state.2));
        self.emit_load_helper(HELPER_TAKE_EXTRA, take_h);
        self.emit_direct_call(callee, undef, args, FOR_IN_ARG_COUNT, first, false);
        self.emit_direct_call(take_h, undef, 0, 0, extra, false);
        self.fn_mut().emit(Op::StoreLocal, first, 0, 0, u32::from(var_slots[0]));
        let idx_r = self.fn_mut().alloc_reg();
        let val_r = self.fn_mut().alloc_reg();
        for (offset, &slot) in var_slots[1..].iter().enumerate() {
            let ci = self.prog.const_exact_int(offset as i64);
            self.fn_mut().emit(Op::LoadConst, idx_r, 0, 0, ci);
            self.fn_mut().emit(Op::GetIndex, val_r, extra, idx_r, 0);
            self.fn_mut().emit(Op::StoreLocal, val_r, 0, 0, u32::from(slot));
        }
        self.fn_mut().next_reg = saved;
    }

    pub(super) fn push_loop(&mut self) -> usize {
        let scope_depth = self.fn_mut().scopes.len();
        self.fn_mut().loops.push(LoopFrame {
            scope_depth,
            break_jumps: Vec::new(),
        });
        self.fn_mut().loops.len() - 1
    }

    pub(super) fn pop_loop(&mut self, _idx: usize, exit_pc: u32) {
        let frame = self.fn_mut().loops.pop().expect("loop stack balanced");
        for jump_pc in frame.break_jumps {
            self.fn_mut().patch_jump(jump_pc, exit_pc);
        }
    }

    pub(super) fn compile_break(&mut self) -> Result<(), String> {
        let Some(top) = self.fn_mut().loops.last() else {
            return Err("break outside loop".into());
        };
        let base_depth = top.scope_depth;
        let close_slots = self.fn_mut().close_slots_above(base_depth);
        self.emit_close_list(&close_slots);
        let j = self.fn_mut().emit(Op::Jump, 0, 0, 0, 0);
        self.fn_mut()
            .loops
            .last_mut()
            .expect("loop checked")
            .break_jumps
            .push(j);
        Ok(())
    }
}
