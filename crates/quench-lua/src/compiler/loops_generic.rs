//! Generic `for..in` iterator loop and loop break-stack compilation.

use super::Compiler;
use super::scope::{HELPER_TAKE_EXTRA, HELPER_TAKE_EXTRA1, LoopFrame, VarStorage};
use crate::ast::{Block, Expr};
use quench_runtime::bytecode::{Emit as _, Operations as _};
use quench_runtime::bytecode::{Operand, Pc, Register};
use quench_runtime::vm::operations::BINARY_OP_VALUE_NOT_EQUAL;

const FOR_IN_ARG_COUNT: u16 = 2;

impl Compiler {
    pub(super) fn compile_for_in(&mut self, vars: &[String], iters: &[Expr], body: &Block) {
        self.push_scope(false);
        let (fn_st, state_st, ctrl_st) = (
            self.fn_mut().alloc_var_storage("", false),
            self.fn_mut().alloc_var_storage("", false),
            self.fn_mut().alloc_var_storage("", false),
        );
        let close_slot = self.fn_mut().declare_slot_var(String::new(), true);
        let storages = [fn_st, state_st, ctrl_st, VarStorage::Slot(close_slot)];
        self.compile_local_assign_storages(&storages, iters);
        self.fn_mut().mark_close_slot(close_slot);
        let (loop_idx, head) = (self.push_loop(), self.fn_mut().code.pc());
        self.push_scope(true);
        let body_scope = self.fn_mut().scopes.len() - 1;
        let var_storages: Vec<VarStorage> = vars
            .iter()
            .map(|v| {
                let s = self.fn_mut().alloc_var_storage(v, false);
                self.fn_mut().push_var(v.clone(), s, false);
                s
            })
            .collect();
        self.invoke_for_in_iter((fn_st, state_st, ctrl_st), &var_storages);
        let j_exit = self.emit_for_in_nil_check(var_storages[0], ctrl_st);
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
        self.pop_scope();
    }

    fn emit_for_in_nil_check(&mut self, first_var: VarStorage, ctrl: VarStorage) -> usize {
        let saved = self.fn_mut().next_reg;
        let v1 = self.load_storage_to_reg(first_var);
        let cu = self.prog.const_undefined();
        let nil_op = self.const_operand_or_load(cu);
        let j_exit = self.fn_mut().code.jump_unless(
            BINARY_OP_VALUE_NOT_EQUAL,
            Operand::register(v1),
            nil_op,
            0,
        );
        self.store_reg_to_storage(ctrl, v1);
        self.fn_mut().next_reg = saved;
        j_exit
    }

    fn invoke_for_in_iter(
        &mut self,
        state: (VarStorage, VarStorage, VarStorage),
        var_storages: &[VarStorage],
    ) {
        let saved = self.fn_mut().next_reg;
        let callee = self.load_storage_to_reg(state.0);
        let undef = self.fn_mut().alloc_reg();
        let args = self.fn_mut().alloc_regs(FOR_IN_ARG_COUNT);
        let first = match var_storages[0] {
            VarStorage::Reg(r) => r,
            VarStorage::Slot(_) => self.fn_mut().alloc_reg(),
        };
        let cu = self.prog.const_undefined();
        self.fn_mut().code.emit_load_const(undef, cu);
        self.move_storage_into(args, state.1);
        self.move_storage_into(args + 1, state.2);
        self.emit_direct_call(callee, undef, args, FOR_IN_ARG_COUNT, first, false);
        self.store_reg_to_storage(var_storages[0], first);
        self.unpack_for_in_tail(undef, &var_storages[1..]);
        self.fn_mut().next_reg = saved;
    }

    fn unpack_for_in_tail(&mut self, undef: Register, tail: &[VarStorage]) {
        let take_h = self.fn_mut().alloc_reg();
        let extra = self.fn_mut().alloc_reg();
        if tail.is_empty() {
            self.emit_load_helper(HELPER_TAKE_EXTRA1, take_h);
            self.emit_direct_call(take_h, undef, 0, 0, extra, false);
            return;
        }
        if tail.len() == 1 {
            self.emit_load_helper(HELPER_TAKE_EXTRA1, take_h);
            let dst = match tail[0] {
                VarStorage::Reg(r) => r,
                VarStorage::Slot(_) => extra,
            };
            self.emit_direct_call(take_h, undef, 0, 0, dst, false);
            self.store_reg_to_storage(tail[0], dst);
            return;
        }
        self.emit_load_helper(HELPER_TAKE_EXTRA, take_h);
        self.emit_direct_call(take_h, undef, 0, 0, extra, false);
        self.unpack_for_in_extra(extra, tail);
    }

    fn unpack_for_in_extra(
        &mut self,
        extra: quench_runtime::bytecode::Register,
        tail: &[VarStorage],
    ) {
        if tail.is_empty() {
            return;
        }
        let idx_r = self.fn_mut().alloc_reg();
        let val_r = self.fn_mut().alloc_reg();
        for (offset, &st) in tail.iter().enumerate() {
            let ci = self.prog.const_exact_int(offset as i64);
            self.fn_mut().code.emit_load_const(idx_r, ci);
            let dst = match st {
                VarStorage::Reg(r) => r,
                VarStorage::Slot(_) => val_r,
            };
            self.fn_mut().code.emit_get_index(dst, extra, idx_r);
            self.store_reg_to_storage(st, dst);
        }
    }

    pub(super) fn push_loop(&mut self) -> usize {
        let scope_depth = self.fn_mut().scopes.len();
        self.fn_mut().loops.push(LoopFrame {
            scope_depth,
            break_jumps: Vec::new(),
        });
        self.fn_mut().loops.len() - 1
    }

    pub(super) fn pop_loop(&mut self, _idx: usize, exit_pc: Pc) {
        let frame = self.fn_mut().loops.pop().expect("loop stack balanced");
        for jump_pc in frame.break_jumps {
            self.fn_mut().code.patch_jump(jump_pc, exit_pc);
        }
    }

    pub(super) fn compile_break(&mut self) -> Result<(), String> {
        let Some(top) = self.fn_mut().loops.last() else {
            return Err("break outside loop".into());
        };
        let base_depth = top.scope_depth;
        let close_slots = self.fn_mut().close_slots_above(base_depth);
        self.emit_close_list(&close_slots);
        let j = self.fn_mut().code.jump(0);
        self.fn_mut()
            .loops
            .last_mut()
            .expect("loop checked")
            .break_jumps
            .push(j);
        Ok(())
    }
}
