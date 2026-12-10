//! Lua 5.4 loop compilation: while, repeat..until, and numeric for.

use super::Compiler;
use super::scope::{HELPER_FOR_PREP_CHECK, HELPER_TAKE_EXTRA};
use crate::ast::{Block, Expr};
use quench_runtime::bytecode::{Op, Operand, Register, UNARY_TYPEOF_INDEX, typeof_name_index};
use quench_runtime::vm::operations::{
    BINARY_OP_EXACT_ADD, BINARY_OP_EXACT_SUB, BINARY_OP_VALUE_EQUAL, binary_operator,
};

const SAFE_FOR_LIMIT: i64 = 1_i64 << 60;
const MAX_FAST_CONST_STEP: u64 = 1_000_000_000;
const BOUNDS_CHECK_BRANCHES: usize = 4;
const FOR_PREP_ARG_COUNT: u16 = 3;
const FOR_PREP_STEP_ARG_OFFSET: u16 = 2;
const FOR_EXTRA_STEP_IDX: i64 = 2;
const FOR_EXTRA_REM_IDX: i64 = 3;
const MODE_SKIP: i64 = 0;
const MODE_ASC: i64 = 1;
const MODE_DESC: i64 = -1;
const MODE_REM: i64 = 2;

impl Compiler {
    pub(super) fn compile_while(&mut self, cond: &Expr, body: &Block) {
        let loop_idx = self.push_loop();
        let head = self.fn_mut().current_pc();
        let cond_reg = self.fn_mut().alloc_reg();
        self.compile_expr_single(cond, cond_reg);
        let j_exit = self.emit_jump_false(cond_reg, 0);
        self.fn_mut().next_reg = cond_reg;

        self.push_scope(true);
        let body_scope = self.fn_mut().scopes.len() - 1;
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
    }

    pub(super) fn compile_repeat(&mut self, body: &Block, cond: &Expr) {
        let loop_idx = self.push_loop();
        let head = self.fn_mut().current_pc();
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
            let cont_pc = self.fn_mut().current_pc();
            if let Some(plan) = self.fn_mut().record_loop_clone(body_scope) {
                self.fn_mut().emit(Op::CloneEnv, 0, 0, 0, plan);
            }
            self.fn_mut().emit(Op::Jump, 0, 0, 0, head);
            let exit_pc = self.fn_mut().current_pc();
            self.fn_mut().patch_jump(j_exit, exit_pc);
            self.pop_scope_with_end(cont_pc);
            self.pop_loop(loop_idx, exit_pc);
        } else {
            let exit_pc = self.fn_mut().current_pc();
            self.pop_scope_unwind_only();
            self.pop_loop(loop_idx, exit_pc);
        }
    }

    pub(super) fn compile_for_num(
        &mut self,
        var: &str,
        start: &Expr,
        stop: &Expr,
        step: Option<&Expr>,
        body: &Block,
    ) {
        let const_step = match step {
            None => Some(1_i64),
            Some(Expr::Int(v, _)) if *v != 0 && v.unsigned_abs() <= MAX_FAST_CONST_STEP => {
                Some(*v)
            }
            _ => None,
        };
        let ctrl_slot = self.fn_mut().alloc_local();
        let lim_slot = self.fn_mut().alloc_local();
        let step_slot = self.fn_mut().alloc_local();
        let rem_slot = self.fn_mut().alloc_local();
        let mode_slot = self.fn_mut().alloc_local();
        let slots = (ctrl_slot, lim_slot, step_slot, rem_slot, mode_slot);
        if let Some(s) = const_step {
            self.emit_fast_or_slow_for_prep(start, stop, s, slots);
        } else {
            self.emit_full_for_prep(start, stop, step, slots);
        }
        self.compile_for_num_loop(var, body, slots);
    }

    fn emit_fast_or_slow_for_prep(
        &mut self,
        start: &Expr,
        stop: &Expr,
        step_val: i64,
        slots: (u16, u16, u16, u16, u16),
    ) {
        let saved = self.fn_mut().next_reg;
        let r_init = self.fn_mut().alloc_reg();
        let r_lim = self.fn_mut().alloc_reg();
        let r_step = self.fn_mut().alloc_reg();
        self.compile_expr_single(start, r_init);
        self.compile_expr_single(stop, r_lim);
        let cs = self.prog.const_exact_int(step_val);
        self.fn_mut().emit(Op::LoadConst, r_step, 0, 0, cs);

        let slow_jumps = [
            self.emit_not_number_jump(r_init),
            self.emit_not_number_jump(r_lim),
            self.emit_outside_safe_bounds(r_init, r_lim),
        ];
        self.store_fast_for_state((r_init, r_lim, r_step), step_val, slots);
        let j_done = self.fn_mut().emit(Op::Jump, 0, 0, 0, 0);

        let slow_pc = self.fn_mut().current_pc();
        for j in slow_jumps {
            self.fn_mut().patch_jump(j, slow_pc);
        }
        self.call_for_prep_helper(r_init, r_lim, r_step, slots);
        let done_pc = self.fn_mut().current_pc();
        self.fn_mut().patch_jump(j_done, done_pc);
        self.fn_mut().next_reg = saved;
    }

    fn store_fast_for_state(
        &mut self,
        regs: (Register, Register, Register),
        step_val: i64,
        slots: (u16, u16, u16, u16, u16),
    ) {
        let (r_init, r_lim, r_step) = regs;
        let (ctrl_slot, lim_slot, step_slot, _rem_slot, mode_slot) = slots;
        self.fn_mut().emit(Op::StoreLocal, r_init, 0, 0, u32::from(ctrl_slot));
        self.fn_mut().emit(Op::StoreLocal, r_lim, 0, 0, u32::from(lim_slot));
        self.fn_mut().emit(Op::StoreLocal, r_step, 0, 0, u32::from(step_slot));
        let mode = if step_val > 0 { MODE_ASC } else { MODE_DESC };
        let cm = self.prog.const_exact_int(mode);
        let r_mode = self.fn_mut().alloc_reg();
        self.fn_mut().emit(Op::LoadConst, r_mode, 0, 0, cm);
        self.fn_mut().emit(Op::StoreLocal, r_mode, 0, 0, u32::from(mode_slot));
    }

    fn emit_not_number_jump(&mut self, val_reg: Register) -> usize {
        let num_idx = typeof_name_index("number").expect("number in TYPEOF_NAMES") as i64;
        let saved = self.fn_mut().next_reg;
        let t_reg = self.fn_mut().alloc_reg();
        let c_reg = self.fn_mut().alloc_reg();
        let eq_reg = self.fn_mut().alloc_reg();
        self.fn_mut()
            .emit(Op::Unary, t_reg, val_reg, 0, UNARY_TYPEOF_INDEX);
        let ci = self.prog.const_exact_int(num_idx);
        self.fn_mut().emit(Op::LoadConst, c_reg, 0, 0, ci);
        self.fn_mut().emit(
            Op::Binary,
            eq_reg,
            Operand::register(t_reg).0,
            Operand::register(c_reg).0,
            BINARY_OP_VALUE_EQUAL,
        );
        let j = self.emit_jump_false(eq_reg, 0);
        self.fn_mut().next_reg = saved;
        j
    }

    fn emit_outside_safe_bounds(&mut self, r_init: Register, r_lim: Register) -> usize {
        let saved = self.fn_mut().next_reg;
        let b_reg = self.fn_mut().alloc_reg();
        let ok_reg = self.fn_mut().alloc_reg();
        let hi = self.prog.const_exact_int(SAFE_FOR_LIMIT);
        let lo = self.prog.const_exact_int(-SAFE_FOR_LIMIT);
        let mut misses = Vec::with_capacity(BOUNDS_CHECK_BRANCHES);
        for &r in &[r_init, r_lim] {
            self.fn_mut().emit(Op::LoadConst, b_reg, 0, 0, hi);
            self.fn_mut().emit(
                Op::Binary,
                ok_reg,
                Operand::register(r).0,
                Operand::register(b_reg).0,
                binary_operator::LessEqualThan,
            );
            misses.push(self.emit_jump_false(ok_reg, 0));
            self.fn_mut().emit(Op::LoadConst, b_reg, 0, 0, lo);
            self.fn_mut().emit(
                Op::Binary,
                ok_reg,
                Operand::register(r).0,
                Operand::register(b_reg).0,
                binary_operator::GreaterEqualThan,
            );
            misses.push(self.emit_jump_false(ok_reg, 0));
        }
        let j_ok = self.fn_mut().emit(Op::Jump, 0, 0, 0, 0);
        let fail_pc = self.fn_mut().current_pc();
        for m in misses {
            self.fn_mut().patch_jump(m, fail_pc);
        }
        let j_slow = self.fn_mut().emit(Op::Jump, 0, 0, 0, 0);
        let ok_pc = self.fn_mut().current_pc();
        self.fn_mut().patch_jump(j_ok, ok_pc);
        self.fn_mut().next_reg = saved;
        j_slow
    }

    fn emit_full_for_prep(
        &mut self,
        start: &Expr,
        stop: &Expr,
        step: Option<&Expr>,
        slots: (u16, u16, u16, u16, u16),
    ) {
        let saved = self.fn_mut().next_reg;
        let r_init = self.fn_mut().alloc_reg();
        let r_lim = self.fn_mut().alloc_reg();
        let r_step = self.fn_mut().alloc_reg();
        self.compile_expr_single(start, r_init);
        self.compile_expr_single(stop, r_lim);
        if let Some(s) = step {
            self.compile_expr_single(s, r_step);
        } else {
            let c1 = self.prog.const_exact_int(1);
            self.fn_mut().emit(Op::LoadConst, r_step, 0, 0, c1);
        }
        self.call_for_prep_helper(r_init, r_lim, r_step, slots);
        self.fn_mut().next_reg = saved;
    }

    fn call_for_prep_helper(
        &mut self,
        r_init: Register,
        r_lim: Register,
        r_step: Register,
        slots: (u16, u16, u16, u16, u16),
    ) {
        let saved = self.fn_mut().next_reg;
        let helper = self.fn_mut().alloc_reg();
        let undef = self.fn_mut().alloc_reg();
        let args = self.fn_mut().alloc_regs(FOR_PREP_ARG_COUNT);
        let mode_r = self.fn_mut().alloc_reg();
        let take_h = self.fn_mut().alloc_reg();
        let extra = self.fn_mut().alloc_reg();
        self.emit_load_helper(HELPER_FOR_PREP_CHECK, helper);
        let cu = self.prog.const_undefined();
        self.fn_mut().emit(Op::LoadConst, undef, 0, 0, cu);
        self.fn_mut().emit(Op::Move, args, r_init, 0, 0);
        self.fn_mut().emit(Op::Move, args + 1, r_lim, 0, 0);
        self.fn_mut()
            .emit(Op::Move, args + FOR_PREP_STEP_ARG_OFFSET, r_step, 0, 0);
        self.emit_load_helper(HELPER_TAKE_EXTRA, take_h);
        self.emit_direct_call(helper, undef, args, FOR_PREP_ARG_COUNT, mode_r, false);
        self.emit_direct_call(take_h, undef, 0, 0, extra, false);
        self.store_for_prep_slots(mode_r, extra, slots);
        self.fn_mut().next_reg = saved;
    }

    fn store_for_prep_slots(
        &mut self,
        mode_r: Register,
        extra: Register,
        slots: (u16, u16, u16, u16, u16),
    ) {
        let (ctrl_slot, lim_slot, step_slot, rem_slot, mode_slot) = slots;
        self.fn_mut()
            .emit(Op::StoreLocal, mode_r, 0, 0, u32::from(mode_slot));
        let idx = self.fn_mut().alloc_reg();
        let val = self.fn_mut().alloc_reg();
        for (i, slot) in [
            (0, ctrl_slot),
            (1, lim_slot),
            (FOR_EXTRA_STEP_IDX, step_slot),
            (FOR_EXTRA_REM_IDX, rem_slot),
        ] {
            let ci = self.prog.const_exact_int(i);
            self.fn_mut().emit(Op::LoadConst, idx, 0, 0, ci);
            self.fn_mut().emit(Op::GetIndex, val, extra, idx, 0);
            self.fn_mut().emit(Op::StoreLocal, val, 0, 0, u32::from(slot));
        }
    }

    fn compile_for_num_loop(
        &mut self,
        var: &str,
        body: &Block,
        slots: (u16, u16, u16, u16, u16),
    ) {
        let (ctrl_slot, lim_slot, step_slot, rem_slot, mode_slot) = slots;
        let loop_idx = self.push_loop();
        let head = self.fn_mut().current_pc();
        let saved = self.fn_mut().next_reg;
        let j_exit = self.emit_for_condition(ctrl_slot, lim_slot, rem_slot, mode_slot);
        self.fn_mut().next_reg = saved;

        self.push_scope(true);
        let body_scope = self.fn_mut().scopes.len() - 1;
        let var_slot = self.fn_mut().declare_var(var.to_owned(), true, None);
        let tmp = self.fn_mut().alloc_reg();
        self.fn_mut().emit(Op::LoadLocal, tmp, 0, 0, u32::from(ctrl_slot));
        self.fn_mut().emit(Op::StoreLocal, tmp, 0, 0, u32::from(var_slot));
        self.fn_mut().next_reg = saved;

        let terminated = self.compile_block_stmts(&body.stmts);
        if !terminated {
            self.emit_for_step(ctrl_slot, step_slot, rem_slot, mode_slot);
            if let Some(plan) = self.fn_mut().record_loop_clone(body_scope) {
                self.fn_mut().emit(Op::CloneEnv, 0, 0, 0, plan);
            }
            self.pop_scope();
            self.fn_mut().emit(Op::Jump, 0, 0, 0, head);
        } else {
            self.pop_scope_unwind_only();
        }
        let end_pc = self.fn_mut().current_pc();
        for j in j_exit {
            self.fn_mut().patch_jump(j, end_pc);
        }
        self.pop_loop(loop_idx, end_pc);
    }

    fn emit_for_condition(
        &mut self,
        ctrl_slot: u16,
        lim_slot: u16,
        rem_slot: u16,
        mode_slot: u16,
    ) -> Vec<usize> {
        let r_mode = self.fn_mut().alloc_reg();
        let r_cmp = self.fn_mut().alloc_reg();
        self.fn_mut().emit(Op::LoadLocal, r_mode, 0, 0, u32::from(mode_slot));
        let j_skip = self.emit_eq_int_jump(r_mode, MODE_SKIP, r_cmp);
        let j_desc_chk = self.emit_eq_int_jump(r_mode, MODE_DESC, r_cmp);
        let j_rem_chk = self.emit_eq_int_jump(r_mode, MODE_REM, r_cmp);

        let (j_exit_asc, j_body_1) =
            self.emit_slot_cmp_jump(ctrl_slot, lim_slot, binary_operator::LessEqualThan);
        let desc_pc = self.fn_mut().current_pc();
        self.fn_mut().patch_jump(j_desc_chk, desc_pc);
        let (j_exit_desc, j_body_2) =
            self.emit_slot_cmp_jump(ctrl_slot, lim_slot, binary_operator::GreaterEqualThan);

        let rem_pc = self.fn_mut().current_pc();
        self.fn_mut().patch_jump(j_rem_chk, rem_pc);
        let j_exit_rem = self.emit_rem_check(rem_slot);
        let body_pc = self.fn_mut().current_pc();
        self.fn_mut().patch_jump(j_body_1, body_pc);
        self.fn_mut().patch_jump(j_body_2, body_pc);
        vec![j_skip, j_exit_asc, j_exit_desc, j_exit_rem]
    }

    fn emit_slot_cmp_jump(&mut self, lhs_slot: u16, rhs_slot: u16, op: u32) -> (usize, usize) {
        let r_lhs = self.fn_mut().alloc_reg();
        let r_rhs = self.fn_mut().alloc_reg();
        let r_cmp = self.fn_mut().alloc_reg();
        self.fn_mut().emit(Op::LoadLocal, r_lhs, 0, 0, u32::from(lhs_slot));
        self.fn_mut().emit(Op::LoadLocal, r_rhs, 0, 0, u32::from(rhs_slot));
        self.fn_mut().emit(
            Op::Binary,
            r_cmp,
            Operand::register(r_lhs).0,
            Operand::register(r_rhs).0,
            op,
        );
        let j_exit = self.emit_jump_false(r_cmp, 0);
        let j_body = self.fn_mut().emit(Op::Jump, 0, 0, 0, 0);
        (j_exit, j_body)
    }

    fn emit_rem_check(&mut self, rem_slot: u16) -> usize {
        let r_rem = self.fn_mut().alloc_reg();
        let r_zero = self.fn_mut().alloc_reg();
        let r_cmp = self.fn_mut().alloc_reg();
        self.fn_mut().emit(Op::LoadLocal, r_rem, 0, 0, u32::from(rem_slot));
        let c0 = self.prog.const_exact_int(0);
        self.fn_mut().emit(Op::LoadConst, r_zero, 0, 0, c0);
        self.fn_mut().emit(
            Op::Binary,
            r_cmp,
            Operand::register(r_rem).0,
            Operand::register(r_zero).0,
            binary_operator::GreaterEqualThan,
        );
        self.emit_jump_false(r_cmp, 0)
    }

    fn emit_eq_int_jump(&mut self, reg: Register, val: i64, scratch: Register) -> usize {
        let c = self.prog.const_exact_int(val);
        let cr = self.fn_mut().alloc_reg();
        self.fn_mut().emit(Op::LoadConst, cr, 0, 0, c);
        self.fn_mut().emit(
            Op::Binary,
            scratch,
            Operand::register(reg).0,
            Operand::register(cr).0,
            BINARY_OP_VALUE_EQUAL,
        );
        self.emit_jump_true(scratch, 0)
    }

    fn emit_for_step(&mut self, ctrl_slot: u16, step_slot: u16, rem_slot: u16, mode_slot: u16) {
        let saved = self.fn_mut().next_reg;
        let r_ctrl = self.fn_mut().alloc_reg();
        let r_step = self.fn_mut().alloc_reg();
        let r_next = self.fn_mut().alloc_reg();
        let r_mode = self.fn_mut().alloc_reg();
        self.fn_mut().emit(Op::LoadLocal, r_mode, 0, 0, u32::from(mode_slot));
        self.fn_mut().emit(Op::LoadLocal, r_ctrl, 0, 0, u32::from(ctrl_slot));
        self.fn_mut().emit(Op::LoadLocal, r_step, 0, 0, u32::from(step_slot));
        self.fn_mut().emit(
            Op::Binary,
            r_next,
            Operand::register(r_ctrl).0,
            Operand::register(r_step).0,
            BINARY_OP_EXACT_ADD,
        );
        self.fn_mut().emit(Op::StoreLocal, r_next, 0, 0, u32::from(ctrl_slot));
        self.emit_for_rem_decrement(rem_slot, r_mode, r_ctrl, r_next);
        self.fn_mut().next_reg = saved;
    }

    fn emit_for_rem_decrement(
        &mut self,
        rem_slot: u16,
        r_mode: Register,
        scratch: Register,
        r_next: Register,
    ) {
        let cmp = self.fn_mut().alloc_reg();
        let c_mode = self.prog.const_exact_int(MODE_REM);
        self.fn_mut().emit(Op::LoadConst, scratch, 0, 0, c_mode);
        self.fn_mut().emit(
            Op::Binary,
            cmp,
            Operand::register(r_mode).0,
            Operand::register(scratch).0,
            BINARY_OP_VALUE_EQUAL,
        );
        let j_not_rem = self.emit_jump_false(cmp, 0);
        let r_rem = self.fn_mut().alloc_reg();
        let c1 = self.prog.const_exact_int(1);
        self.fn_mut().emit(Op::LoadLocal, r_rem, 0, 0, u32::from(rem_slot));
        self.fn_mut().emit(Op::LoadConst, scratch, 0, 0, c1);
        self.fn_mut().emit(
            Op::Binary,
            r_next,
            Operand::register(r_rem).0,
            Operand::register(scratch).0,
            BINARY_OP_EXACT_SUB,
        );
        self.fn_mut().emit(Op::StoreLocal, r_next, 0, 0, u32::from(rem_slot));
        let end = self.fn_mut().current_pc();
        self.fn_mut().patch_jump(j_not_rem, end);
    }
}
