//! Generic `for..in` iterator loop and loop break-stack compilation.

use super::Compiler;
use super::scope::{LoopFrame, ScopeKind, VarStorage};
use crate::ast::{Block, Expr};
use crate::error::{LuaError, LuaErrorKind};
use quench_runtime::bytecode::{Emit as _, Operations as _};
use quench_runtime::bytecode::{IteratorWindow, Operand, Pc};
use quench_runtime::vm::operations::BINARY_OP_VALUE_NOT_EQUAL;

impl Compiler {
    pub(super) fn compile_for_in(&mut self, vars: &[String], iters: &[Expr], body: &Block) {
        self.push_scope(ScopeKind::Block);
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
        self.push_scope(ScopeKind::Loop);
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
        let flow = self.compile_block_stmts(&body.stmts);
        self.close_loop_body(flow, body_scope, head);
        self.exit_loop(loop_idx, &[j_exit]);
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
            Pc::UNPATCHED,
        );
        self.store_reg_to_storage(ctrl, v1);
        self.fn_mut().next_reg = saved;
        j_exit
    }

    /// `A, A+1, A+2 = next, state, control`; `IteratorCall` writes the loop variables to A+4 onward.
    fn invoke_for_in_iter(
        &mut self,
        state: (VarStorage, VarStorage, VarStorage),
        var_storages: &[VarStorage],
    ) {
        let saved = self.fn_mut().next_reg;
        let Some(window) = IteratorWindow::checked(saved, var_storages.len(), u16::MAX) else {
            self.error = Some(LuaError::unlocated(LuaErrorKind::InvalidProgram(
                "iterator window exceeds the register domain".into(),
            )));
            return;
        };
        self.fn_mut().alloc_regs(window.width());
        let [next, receiver, control] = window.inputs();
        self.move_storage_into(next, state.0);
        self.move_storage_into(receiver, state.1);
        self.move_storage_into(control, state.2);
        let results = window.results();
        self.fn_mut().code.emit_iterator_call(next, results.count);
        for (&storage, result) in var_storages.iter().zip(results.registers()) {
            self.store_reg_to_storage(storage, result);
        }
        self.fn_mut().next_reg = saved;
    }

    pub(super) fn push_loop(&mut self) -> usize {
        let scope_depth = self.fn_mut().scopes.len();
        self.fn_mut().loops.push(LoopFrame {
            counter: None,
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

    pub(super) fn compile_break(&mut self) -> Result<(), LuaError> {
        let Some(top) = self.fn_mut().loops.last() else {
            return Err(LuaError::unlocated(LuaErrorKind::BreakOutsideLoop));
        };
        let base_depth = top.scope_depth;
        let close_slots = self.fn_mut().close_slots_above(base_depth);
        self.emit_close_list(&close_slots);
        let j = self.fn_mut().code.jump(Pc::UNPATCHED);
        self.fn_mut()
            .loops
            .last_mut()
            .expect("loop checked")
            .break_jumps
            .push(j);
        Ok(())
    }
}
