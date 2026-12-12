//! Lua 5.4 counted numeric `for` loop compilation with canonical fast path.

use super::Compiler;
use super::loops_num_scan::{
    MAX_SPLIT_FOR_DEPTH, SAFE_FOR_LIMIT, block_allows_split, is_safe_int_literal, safe_const_step,
    safe_int_start, step_cmp_op,
};
use super::scope::{HELPER_FOR_PREP_CHECK, HELPER_TAKE_EXTRA, VarStorage};
use crate::ast::{Block, Expr};
use quench_runtime::bytecode::{Emit as _, Operations as _};
use quench_runtime::bytecode::{Operand, Pc, Register, UNARY_TYPEOF_INDEX, typeof_name_index};
use quench_runtime::vm::operations::{BINARY_OP_EXACT_ADD, BINARY_OP_EXACT_SUB, binary_operator};

const FOR_PREP_ARG_COUNT: u16 = 3;
const FOR_PREP_STEP_ARG_OFFSET: u16 = 2;
const FOR_EXTRA_STEP_IDX: i64 = 2;
const FOR_EXTRA_REM_IDX: i64 = 3;
const MODE_SKIP: i64 = 0;
const MODE_ASC: i64 = 1;
const MODE_DESC: i64 = -1;
const MODE_REM: i64 = 2;

#[derive(Clone, Copy)]
struct ForStateRegs {
    ctrl: Register,
    lim: Register,
    step: Register,
    rem: Register,
    mode: Register,
}

impl Compiler {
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
            Some(expr) => safe_const_step(expr),
        };
        if let Some(step_val) = const_step
            && self.cold_for_depth == 0
            && self.split_for_depth < MAX_SPLIT_FOR_DEPTH
            && block_allows_split(&body.stmts)
        {
            self.compile_fast_split_for(var, start, stop, step_val, body);
            return;
        }
        self.compile_general_for(var, start, stop, (step, const_step), body);
    }

    fn compile_fast_split_for(
        &mut self,
        var: &str,
        start: &Expr,
        stop: &Expr,
        step_val: i64,
        body: &Block,
    ) {
        self.push_scope(false);
        let r_ctrl = self.fn_mut().alloc_reg();
        let r_lim = self.fn_mut().alloc_reg();
        self.compile_expr_single(start, r_ctrl);
        self.compile_expr_single(stop, r_lim);
        let start_int = safe_int_start(start, step_val, |name| self.fn_state().is_safe_int_var(name));
        let guard_jumps = self.emit_split_for_guards((start_int, r_ctrl), (stop, r_lim));
        let loop_idx = self.push_loop();
        let head = self.fn_mut().code.pc();
        self.split_for_depth += 1;
        let end_pc = self.emit_canonical_for_body(var, (r_ctrl, r_lim, step_val, start_int), body);
        self.split_for_depth -= 1;
        if guard_jumps.is_empty() {
            self.pop_loop(loop_idx, end_pc);
        } else {
            let after_cold = self.emit_cold_split_for_tail(
                var,
                (r_ctrl, r_lim, step_val, start_int),
                &guard_jumps,
                head,
                body,
            );
            self.pop_loop(loop_idx, after_cold);
        }
        self.pop_scope();
    }

    fn emit_split_for_guards(
        &mut self,
        (start_int, r_ctrl): (bool, Register),
        (stop, r_lim): (&Expr, Register),
    ) -> Vec<Pc> {
        let mut misses = Vec::new();
        if !start_int {
            self.emit_num_range_guard(r_ctrl, &mut misses);
        }
        if !is_safe_int_literal(stop) {
            self.emit_num_range_guard(r_lim, &mut misses);
        }
        misses
    }

    fn emit_canonical_for_body(
        &mut self,
        var: &str,
        (r_ctrl, r_lim, step_val, start_int): (Register, Register, i64, bool),
        body: &Block,
    ) -> Pc {
        let head = self.fn_mut().code.pc();
        let cmp_op = step_cmp_op(step_val > 0);
        let j_exit = self.emit_cmp_jump_false(cmp_op, r_ctrl, Operand::register(r_lim));
        self.bind_for_body_and_close(
            var,
            r_ctrl,
            (Some(r_ctrl), start_int),
            body,
            |this| this.emit_canonical_for_step(r_ctrl, step_val, start_int),
            head,
        );
        let end_pc = self.fn_mut().code.pc();
        self.fn_mut().code.patch_jump(j_exit, end_pc);
        end_pc
    }

    fn emit_canonical_for_step(&mut self, r_ctrl: Register, step_val: i64, start_int: bool) {
        if start_int && (step_val == 1 || step_val == -1) {
            self.fn_mut()
                .code
                .emit_inc_dec(r_ctrl, r_ctrl, u32::from(step_val < 0));
            return;
        }
        let c_step = self.prog.const_exact_int(step_val);
        let step_op = self.const_operand_or_load(c_step);
        self.fn_mut().code.emit_binary(
            r_ctrl,
            Operand::register(r_ctrl),
            step_op,
            BINARY_OP_EXACT_ADD,
        );
    }

    fn bind_for_body_and_close(
        &mut self,
        var: &str,
        src_ctrl: Register,
        (reuse_ctrl_reg, safe_int): (Option<Register>, bool),
        body: &Block,
        emit_step: impl FnOnce(&mut Self),
        head: Pc,
    ) {
        self.push_scope(true);
        let body_scope = self.fn_mut().scopes.len() - 1;
        if let Some(r_ctrl) = reuse_ctrl_reg
            && !self.fn_mut().is_captured(var)
        {
            self.fn_mut()
                .push_var(var.to_owned(), VarStorage::Reg(r_ctrl), true);
        } else {
            let var_storage = self.fn_mut().alloc_var_storage(var, false);
            self.fn_mut().push_var(var.to_owned(), var_storage, true);
            self.store_reg_to_storage(var_storage, src_ctrl);
        }
        if safe_int {
            self.fn_mut().mark_top_var_safe_int();
        }
        let terminated = self.compile_block_stmts(&body.stmts);
        if !terminated {
            emit_step(self);
            if let Some(plan) = self.fn_mut().record_loop_clone(body_scope) {
                self.fn_mut().code.emit_clone_env(plan);
            }
            self.pop_scope();
            self.fn_mut().code.jump(head);
        } else {
            self.pop_scope_unwind_only();
        }
    }

    fn emit_cold_split_for_tail(
        &mut self,
        var: &str,
        (r_ctrl, r_lim, step_val, start_int): (Register, Register, i64, bool),
        guard_jumps: &[Pc],
        head: Pc,
        body: &Block,
    ) -> Pc {
        let j_after = self.fn_mut().code.jump(0);
        let slow_pc = self.fn_mut().code.pc();
        for &j in guard_jumps {
            self.fn_mut().code.patch_jump(j, slow_pc);
        }
        let saved = self.fn_mut().next_reg;
        let state = self.alloc_for_state_regs();
        let cs = self.prog.const_exact_int(step_val);
        let r_step_in = self.fn_mut().alloc_reg();
        self.fn_mut().code.emit_load_const(r_step_in, cs);
        self.call_for_prep_helper((r_ctrl, r_lim, r_step_in), state);
        let j_skip = self.emit_eq_int_jump(state.mode, MODE_SKIP);
        if !start_int {
            let j_rem = self.emit_eq_int_jump(state.mode, MODE_REM);
            self.fn_mut().code.emit_move(r_ctrl, state.ctrl);
            self.fn_mut().code.emit_move(r_lim, state.lim);
            self.fn_mut().code.jump(head);
            let rem_pc = self.fn_mut().code.pc();
            self.fn_mut().code.patch_jump(j_rem, rem_pc);
        }
        self.cold_for_depth += 1;
        self.emit_cold_rem_loop(var, state, body);
        self.cold_for_depth -= 1;
        let after_cold = self.fn_mut().code.pc();
        self.fn_mut().code.patch_jump(j_after, after_cold);
        self.fn_mut().code.patch_jump(j_skip, after_cold);
        self.fn_mut().next_reg = saved;
        after_cold
    }

    fn emit_cold_rem_loop(&mut self, var: &str, state: ForStateRegs, body: &Block) {
        let rem_loop = self.push_loop();
        let rem_head = self.fn_mut().code.pc();
        let c0 = self.prog.const_exact_int(0);
        let zero_op = self.const_operand_or_load(c0);
        let j_exit =
            self.emit_cmp_jump_false(binary_operator::GreaterEqualThan, state.rem, zero_op);
        self.bind_for_body_and_close(
            var,
            state.ctrl,
            (None, false),
            body,
            |this| {
                this.fn_mut().code.emit_binary(
                    state.ctrl,
                    Operand::register(state.ctrl),
                    Operand::register(state.step),
                    BINARY_OP_EXACT_ADD,
                );
                let c1 = this.prog.const_exact_int(1);
                let one_op = this.const_operand_or_load(c1);
                this.fn_mut().code.emit_binary(
                    state.rem,
                    Operand::register(state.rem),
                    one_op,
                    BINARY_OP_EXACT_SUB,
                );
            },
            rem_head,
        );
        let rem_end = self.fn_mut().code.pc();
        self.fn_mut().code.patch_jump(j_exit, rem_end);
        self.pop_loop(rem_loop, rem_end);
    }

    fn compile_general_for(
        &mut self,
        var: &str,
        start: &Expr,
        stop: &Expr,
        (step, const_step): (Option<&Expr>, Option<i64>),
        body: &Block,
    ) {
        self.push_scope(false);
        let state = self.alloc_for_state_regs();
        if let Some(step_val) = const_step {
            self.emit_fast_or_slow_for_prep(start, stop, step_val, state);
        } else {
            self.emit_full_for_prep(start, stop, step, state);
        }
        let loop_idx = self.push_loop();
        let head = self.fn_mut().code.pc();
        let j_exits = self.emit_for_condition(state);
        self.bind_for_body_and_close(
            var,
            state.ctrl,
            (None, false),
            body,
            |this| this.emit_general_for_step(state),
            head,
        );
        let end_pc = self.fn_mut().code.pc();
        for j in j_exits {
            self.fn_mut().code.patch_jump(j, end_pc);
        }
        self.pop_loop(loop_idx, end_pc);
        self.pop_scope();
    }

    fn alloc_for_state_regs(&mut self) -> ForStateRegs {
        ForStateRegs {
            ctrl: self.fn_mut().alloc_reg(),
            lim: self.fn_mut().alloc_reg(),
            step: self.fn_mut().alloc_reg(),
            rem: self.fn_mut().alloc_reg(),
            mode: self.fn_mut().alloc_reg(),
        }
    }

    fn emit_fast_or_slow_for_prep(
        &mut self,
        start: &Expr,
        stop: &Expr,
        step_val: i64,
        state: ForStateRegs,
    ) {
        self.compile_expr_single(start, state.ctrl);
        self.compile_expr_single(stop, state.lim);
        let cs = self.prog.const_exact_int(step_val);
        self.fn_mut().code.emit_load_const(state.step, cs);
        let mut misses = Vec::new();
        if !is_safe_int_literal(start) {
            self.emit_num_range_guard(state.ctrl, &mut misses);
        }
        if !is_safe_int_literal(stop) {
            self.emit_num_range_guard(state.lim, &mut misses);
        }
        let mode = if step_val > 0 { MODE_ASC } else { MODE_DESC };
        let cm = self.prog.const_exact_int(mode);
        self.fn_mut().code.emit_load_const(state.mode, cm);
        if misses.is_empty() {
            return;
        }
        let j_done = self.fn_mut().code.jump(0);
        let slow_pc = self.fn_mut().code.pc();
        for m in misses {
            self.fn_mut().code.patch_jump(m, slow_pc);
        }
        self.call_for_prep_helper((state.ctrl, state.lim, state.step), state);
        let done_pc = self.fn_mut().code.pc();
        self.fn_mut().code.patch_jump(j_done, done_pc);
    }

    fn emit_full_for_prep(
        &mut self,
        start: &Expr,
        stop: &Expr,
        step: Option<&Expr>,
        state: ForStateRegs,
    ) {
        self.compile_expr_single(start, state.ctrl);
        self.compile_expr_single(stop, state.lim);
        if let Some(s) = step {
            self.compile_expr_single(s, state.step);
        } else {
            let c1 = self.prog.const_exact_int(1);
            self.fn_mut().code.emit_load_const(state.step, c1);
        }
        self.call_for_prep_helper((state.ctrl, state.lim, state.step), state);
    }

    fn emit_num_range_guard(&mut self, val_reg: Register, misses: &mut Vec<Pc>) {
        let num_idx = typeof_name_index("number").expect("number in TYPEOF_NAMES") as i64;
        let saved = self.fn_mut().next_reg;
        let t_reg = self.fn_mut().alloc_reg();
        self.fn_mut()
            .code
            .emit_unary(t_reg, val_reg, 0, UNARY_TYPEOF_INDEX);
        let ci = self.prog.const_exact_int(num_idx);
        let c_num = self.const_operand_or_load(ci);
        misses.push(self.emit_cmp_jump_false(binary_operator::StrictEquality, t_reg, c_num));
        let c_hi = self.prog.const_exact_int(SAFE_FOR_LIMIT);
        let hi_op = self.const_operand_or_load(c_hi);
        misses.push(self.emit_cmp_jump_false(binary_operator::LessEqualThan, val_reg, hi_op));
        let c_lo = self.prog.const_exact_int(-SAFE_FOR_LIMIT);
        let lo_op = self.const_operand_or_load(c_lo);
        misses.push(self.emit_cmp_jump_false(binary_operator::GreaterEqualThan, val_reg, lo_op));
        self.fn_mut().next_reg = saved;
    }

    fn call_for_prep_helper(
        &mut self,
        (r_init, r_lim, r_step): (Register, Register, Register),
        state: ForStateRegs,
    ) {
        let saved = self.fn_mut().next_reg;
        let helper = self.fn_mut().alloc_reg();
        let undef = self.fn_mut().alloc_reg();
        let args = self.fn_mut().alloc_regs(FOR_PREP_ARG_COUNT);
        let take_h = self.fn_mut().alloc_reg();
        let extra = self.fn_mut().alloc_reg();
        self.emit_load_helper(HELPER_FOR_PREP_CHECK, helper);
        let cu = self.prog.const_undefined();
        self.fn_mut().code.emit_load_const(undef, cu);
        self.fn_mut().code.emit_move(args, r_init);
        self.fn_mut().code.emit_move(args + 1, r_lim);
        self.fn_mut()
            .code
            .emit_move(args + FOR_PREP_STEP_ARG_OFFSET, r_step);
        self.emit_load_helper(HELPER_TAKE_EXTRA, take_h);
        self.emit_direct_call(helper, undef, args, FOR_PREP_ARG_COUNT, state.mode, false);
        self.emit_direct_call(take_h, undef, 0, 0, extra, false);
        let idx = self.fn_mut().alloc_reg();
        for (i, dst) in [
            (0, state.ctrl),
            (1, state.lim),
            (FOR_EXTRA_STEP_IDX, state.step),
            (FOR_EXTRA_REM_IDX, state.rem),
        ] {
            let ci = self.prog.const_exact_int(i);
            self.fn_mut().code.emit_load_const(idx, ci);
            self.fn_mut().code.emit_get_index(dst, extra, idx);
        }
        self.fn_mut().next_reg = saved;
    }

    fn emit_for_condition(&mut self, state: ForStateRegs) -> Vec<Pc> {
        let j_skip = self.emit_eq_int_jump(state.mode, MODE_SKIP);
        let j_desc = self.emit_eq_int_jump(state.mode, MODE_DESC);
        let j_rem = self.emit_eq_int_jump(state.mode, MODE_REM);
        let j_exit_asc = self.emit_cmp_jump_false(
            binary_operator::LessEqualThan,
            state.ctrl,
            Operand::register(state.lim),
        );
        let j_body_1 = self.fn_mut().code.jump(0);
        let desc_pc = self.fn_mut().code.pc();
        self.fn_mut().code.patch_jump(j_desc, desc_pc);
        let j_exit_desc = self.emit_cmp_jump_false(
            binary_operator::GreaterEqualThan,
            state.ctrl,
            Operand::register(state.lim),
        );
        let j_body_2 = self.fn_mut().code.jump(0);
        let rem_pc = self.fn_mut().code.pc();
        self.fn_mut().code.patch_jump(j_rem, rem_pc);
        let c0 = self.prog.const_exact_int(0);
        let saved = self.fn_mut().next_reg;
        let zero_op = self.const_operand_or_load(c0);
        let j_exit_rem =
            self.emit_cmp_jump_false(binary_operator::GreaterEqualThan, state.rem, zero_op);
        self.fn_mut().next_reg = saved;
        let body_pc = self.fn_mut().code.pc();
        self.fn_mut().code.patch_jump(j_body_1, body_pc);
        self.fn_mut().code.patch_jump(j_body_2, body_pc);
        vec![j_skip, j_exit_asc, j_exit_desc, j_exit_rem]
    }

    fn emit_eq_int_jump(&mut self, reg: Register, val: i64) -> Pc {
        let saved = self.fn_mut().next_reg;
        let c = self.prog.const_exact_int(val);
        let val_op = self.const_operand_or_load(c);
        let j = self.emit_cmp_jump_false(binary_operator::StrictInequality, reg, val_op);
        self.fn_mut().next_reg = saved;
        j
    }

    fn emit_cmp_jump_false(&mut self, op: u32, left: Register, right: Operand) -> usize {
        self.fn_mut()
            .code
            .jump_unless(op, Operand::register(left), right, 0)
    }

    fn emit_general_for_step(&mut self, state: ForStateRegs) {
        self.fn_mut().code.emit_binary(
            state.ctrl,
            Operand::register(state.ctrl),
            Operand::register(state.step),
            BINARY_OP_EXACT_ADD,
        );
        let saved = self.fn_mut().next_reg;
        let cm = self.prog.const_exact_int(MODE_REM);
        let mode_op = self.const_operand_or_load(cm);
        let j_not_rem =
            self.emit_cmp_jump_false(binary_operator::StrictEquality, state.mode, mode_op);
        let c1 = self.prog.const_exact_int(1);
        let one_op = self.const_operand_or_load(c1);
        self.fn_mut().code.emit_binary(
            state.rem,
            Operand::register(state.rem),
            one_op,
            BINARY_OP_EXACT_SUB,
        );
        let end = self.fn_mut().code.pc();
        self.fn_mut().code.patch_jump(j_not_rem, end);
        self.fn_mut().next_reg = saved;
    }
}
