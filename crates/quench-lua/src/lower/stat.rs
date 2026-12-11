//! Statement and control-flow lowering for Lua AST onto `FunctionBuilder`.

use super::{FnCx, ZERO, expr::strip_parens};
use crate::ast::{Block, Expr, Stat, Var};
use quench_runtime::{IrBinOp, IrConst, Local, Reg};

const ONE: f64 = 1.0;
const NEG_ONE: f64 = -1.0;
const FOR_STATE_REGS: usize = 3;
const FOR_STATE_INDEX: usize = 1;
const FOR_CTRL_INDEX: usize = 2;
const FOR_STEP_ARGC: u16 = 2;
const MAX_IPAIRS_VARS: usize = 2;

impl<'a, 'p, 'b> FnCx<'a, 'p, 'b> {
    /// Lowers a sequence of statements and an optional trailing `return`.
    pub(super) fn lower_block(&mut self, block: &'a Block) {
        for stat in &block.stats {
            self.lower_stat(stat);
        }
        if let Some(exprs) = &block.ret {
            self.lower_return(exprs);
        }
    }

    fn lower_stat(&mut self, stat: &'a Stat) {
        match stat {
            Stat::Expr(expr) => self.lower_expr_stat(expr),
            Stat::Assign(lhs, rhs) => self.lower_assign(lhs, rhs),
            Stat::Local(vars, exprs) => self.lower_local(vars, exprs),
            Stat::LocalFunction(var, func) => self.lower_local_fn(var, func),
            Stat::Do(body) => self.lower_block(body),
            _ => self.lower_control_stat(stat),
        }
    }

    fn lower_control_stat(&mut self, stat: &'a Stat) {
        match stat {
            Stat::While(cond, body) => self.lower_while(cond, body),
            Stat::Repeat(body, cond) => self.lower_repeat(body, cond),
            Stat::If(branches, else_body) => self.lower_if(branches, else_body.as_ref()),
            Stat::NumericFor(var, start, limit, step, body) => {
                self.lower_numeric_for(var, start, limit, step.as_ref(), body);
            }
            Stat::GenericFor(vars, exprs, body, _) => self.lower_generic_for(vars, exprs, body),
            Stat::Break => self.lower_break(),
            Stat::Goto(_) | Stat::Label(_) => {}
            _ => unreachable!("non-control stat handled by lower_stat"),
        }
    }

    fn lower_expr_stat(&mut self, expr: &'a Expr) {
        let mark = self.fb.reg_mark();
        let tmp = self.fb.alloc_reg();
        self.expr_into(expr, tmp);
        self.fb.free_regs_to(mark);
    }

    fn lower_local_fn(&mut self, var: &Var, func: &'a crate::ast::Function) {
        let local = self.declare_var(var);
        if !self.facts.is_reassigned(var) {
            self.fb.mark_declared_function(local);
        }
        let mark = self.fb.reg_mark();
        let closure = self.fb.alloc_reg();
        self.emit_closure(func, Some(var.name.clone()), closure);
        self.fb.store_local(local, closure, true);
        self.fb.free_regs_to(mark);
    }

    fn lower_local(&mut self, vars: &[Var], exprs: &'a [Expr]) {
        let locals: Vec<Local> = vars.iter().map(|v| self.declare_var(v)).collect();
        let mark = self.fb.reg_mark();
        let regs = self.eval_rhs_list(vars.len(), exprs);
        for (local, reg) in locals.into_iter().zip(regs) {
            self.fb.store_local(local, reg, true);
        }
        self.fb.free_regs_to(mark);
    }

    fn lower_assign(&mut self, lhs: &'a [Expr], rhs: &'a [Expr]) {
        let mark = self.fb.reg_mark();
        let vals = self.eval_rhs_list(lhs.len(), rhs);
        for (target, val) in lhs.iter().zip(vals).rev() {
            self.store_lvalue(target, val);
        }
        self.fb.free_regs_to(mark);
    }

    fn eval_rhs_list(&mut self, target_count: usize, exprs: &'a [Expr]) -> Vec<Reg> {
        let tail_multi = exprs.len() < target_count && exprs.last().is_some_and(Expr::is_multi);
        if tail_multi {
            self.fb_eval_multi_rhs(target_count, exprs)
        } else {
            self.eval_exact_rhs(target_count, exprs)
        }
    }

    fn eval_exact_rhs(&mut self, target_count: usize, exprs: &'a [Expr]) -> Vec<Reg> {
        let mut regs = Vec::with_capacity(target_count);
        for (idx, expr) in exprs.iter().enumerate() {
            if idx < target_count {
                regs.push(self.eval_expr(expr));
            } else {
                self.lower_expr_stat(expr);
            }
        }
        while regs.len() < target_count {
            regs.push(self.undef_reg);
        }
        regs
    }

    fn fb_eval_multi_rhs(&mut self, target_count: usize, exprs: &'a [Expr]) -> Vec<Reg> {
        let mut regs = Vec::with_capacity(target_count);
        let tail_idx = exprs.len() - 1;
        for expr in &exprs[..tail_idx] {
            regs.push(self.eval_expr(expr));
        }
        self.call_helper_unit("$mclear");
        regs.push(self.eval_multi_expr(&exprs[tail_idx]));
        let idx_reg = self.fb.alloc_reg();
        let mut extra = 0usize;
        while regs.len() < target_count {
            let dst = self.fb.alloc_reg();
            self.fb.load_const(idx_reg, IrConst::Number(extra as f64));
            self.call_helper("$mget", &[idx_reg], dst);
            regs.push(dst);
            extra += 1;
        }
        regs
    }

    fn lower_while(&mut self, cond: &'a Expr, body: &'a Block) {
        let head = self.fb.new_label();
        let exit = self.fb.new_label();
        self.break_labels.push(exit);
        self.fb.bind_label(head);
        self.branch_if_false(cond, exit);
        self.lower_block(body);
        self.fb.jump(head);
        self.fb.bind_label(exit);
        self.break_labels.pop();
    }

    fn lower_repeat(&mut self, body: &'a Block, cond: &'a Expr) {
        let head = self.fb.new_label();
        let exit = self.fb.new_label();
        self.break_labels.push(exit);
        self.fb.bind_label(head);
        self.lower_block(body);
        self.branch_if_false(cond, head);
        self.fb.bind_label(exit);
        self.break_labels.pop();
    }

    fn lower_if(&mut self, branches: &'a [(Expr, Block)], else_body: Option<&'a Block>) {
        let end = self.fb.new_label();
        for (cond, body) in branches {
            let next = self.fb.new_label();
            self.branch_if_false(cond, next);
            self.lower_block(body);
            self.fb.jump(end);
            self.fb.bind_label(next);
        }
        if let Some(body) = else_body {
            self.lower_block(body);
        }
        self.fb.bind_label(end);
    }

    fn lower_numeric_for(
        &mut self,
        var: &Var,
        start: &'a Expr,
        limit: &'a Expr,
        step: Option<&'a Expr>,
        body: &'a Block,
    ) {
        let local = self.declare_var(var);
        let mark = self.fb.reg_mark();
        let init_val = self.eval_expr(start);
        let limit_reg = self.eval_expr(limit);
        let static_step = static_step_num(step);
        let step_reg = if static_step.is_none() {
            step.map(|s| self.eval_expr(s))
        } else {
            None
        };
        self.fb.store_local(local, init_val, true);
        let head = self.fb.new_label();
        let exit = self.fb.new_label();
        self.break_labels.push(exit);
        self.fb.bind_label(head);
        let guard_step = static_step.or_else(|| {
            step.filter(|e| self.facts.is_non_negative(e))
                .map(|_| ZERO)
        });
        self.emit_for_guard(local, limit_reg, guard_step, step_reg, exit);
        self.lower_block(body);
        self.emit_for_step(local, static_step, step_reg);
        self.fb.jump(head);
        self.fb.bind_label(exit);
        self.break_labels.pop();
        self.fb.free_regs_to(mark);
    }

    fn emit_for_guard(
        &mut self,
        local: Local,
        limit_reg: Reg,
        static_step: Option<f64>,
        step_reg: Option<Reg>,
        exit: quench_runtime::Label,
    ) {
        let mark = self.fb.reg_mark();
        let cur = self.fb.alloc_reg();
        self.fb.load_local(cur, local);
        if let Some(s) = static_step {
            let cmp = if s >= ZERO { IrBinOp::Le } else { IrBinOp::Ge };
            self.fb.jump_compare_false(cmp, cur, limit_reg, exit);
        } else if let Some(s_reg) = step_reg {
            let zero = self.fb.alloc_reg();
            let neg_branch = self.fb.new_label();
            let in_bounds = self.fb.new_label();
            self.fb.load_const(zero, IrConst::Number(ZERO));
            self.fb.jump_compare_false(IrBinOp::Ge, s_reg, zero, neg_branch);
            self.fb.jump_compare_false(IrBinOp::Le, cur, limit_reg, exit);
            self.fb.jump(in_bounds);
            self.fb.bind_label(neg_branch);
            self.fb.jump_compare_false(IrBinOp::Ge, cur, limit_reg, exit);
            self.fb.bind_label(in_bounds);
        }
        self.fb.free_regs_to(mark);
    }

    fn emit_for_step(&mut self, local: Local, static_step: Option<f64>, step_reg: Option<Reg>) {
        let mark = self.fb.reg_mark();
        let cur = self.fb.alloc_reg();
        let next = self.fb.alloc_reg();
        self.fb.load_local(cur, local);
        if static_step == Some(ONE) {
            self.fb.inc_dec(next, cur, false);
        } else if static_step == Some(NEG_ONE) {
            self.fb.inc_dec(next, cur, true);
        } else if let Some(s) = static_step {
            let s_reg = self.fb.alloc_reg();
            self.fb.load_const(s_reg, IrConst::Number(s));
            self.fb.binary(next, IrBinOp::Add, cur, s_reg);
        } else if let Some(s_reg) = step_reg {
            self.fb.binary(next, IrBinOp::Add, cur, s_reg);
        }
        self.fb.store_local(local, next, false);
        self.fb.free_regs_to(mark);
    }

    fn lower_generic_for(&mut self, vars: &[Var], exprs: &'a [Expr], body: &'a Block) {
        if let Some(tbl_expr) = (!self.facts.global_assigned("ipairs")
            && (1..=MAX_IPAIRS_VARS).contains(&vars.len()))
        .then(|| ipairs_target(exprs))
        .flatten()
        {
            self.lower_ipairs_for(vars, tbl_expr, body);
            return;
        }
        let locals: Vec<Local> = vars.iter().map(|v| self.declare_var(v)).collect();
        let mark = self.fb.reg_mark();
        let init = self.eval_rhs_list(FOR_STATE_REGS, exprs);
        let (iter_fn, state_reg, var_reg) = (init[0], init[FOR_STATE_INDEX], init[FOR_CTRL_INDEX]);
        let head = self.fb.new_label();
        let exit = self.fb.new_label();
        self.break_labels.push(exit);
        self.fb.bind_label(head);
        let call_mark = self.fb.reg_mark();
        let args_base = self.fb.alloc_reg_window(FOR_STEP_ARGC);
        self.fb.mov(args_base, state_reg);
        self.fb.mov(args_base + 1, var_reg);
        let first_val = self.fb.alloc_reg();
        if locals.len() > 1 {
            self.call_helper_unit("$mclear");
        }
        self.fb.call(first_val, iter_fn, self.undef_reg, args_base, FOR_STEP_ARGC);
        self.fb.jump_compare_false(IrBinOp::StrictNe, first_val, self.undef_reg, exit);
        self.fb.store_local(locals[0], first_val, true);
        self.fb.mov(var_reg, first_val);
        self.store_generic_for_extra(&locals[1..]);
        self.fb.free_regs_to(call_mark);
        self.lower_block(body);
        self.fb.jump(head);
        self.fb.bind_label(exit);
        self.break_labels.pop();
        self.fb.free_regs_to(mark);
    }

    fn store_generic_for_extra(&mut self, extra: &[Local]) {
        if extra.is_empty() {
            return;
        }
        let idx_reg = self.fb.alloc_reg();
        let val_reg = self.fb.alloc_reg();
        for (i, &local) in extra.iter().enumerate() {
            self.fb.load_const(idx_reg, IrConst::Number(i as f64));
            self.call_helper("$mget", &[idx_reg], val_reg);
            self.fb.store_local(local, val_reg, true);
        }
    }

    fn lower_ipairs_for(&mut self, vars: &[Var], tbl_expr: &'a Expr, body: &'a Block) {
        let locals: Vec<Local> = vars.iter().map(|v| self.declare_var(v)).collect();
        let mark = self.fb.reg_mark();
        let tbl = self.eval_expr(tbl_expr);
        let idx = self.fb.alloc_reg();
        let val = self.fb.alloc_reg();
        self.fb.load_const(idx, IrConst::Number(ONE));
        let head = self.fb.new_label();
        let exit = self.fb.new_label();
        self.break_labels.push(exit);
        self.fb.bind_label(head);
        self.fb.get_index(val, tbl, idx);
        self.fb.jump_compare_false(IrBinOp::StrictNe, val, self.undef_reg, exit);
        self.fb.store_local(locals[0], idx, true);
        if let Some(&val_local) = locals.get(1) {
            self.fb.store_local(val_local, val, true);
        }
        self.lower_block(body);
        self.fb.inc_dec(idx, idx, false);
        self.fb.jump(head);
        self.fb.bind_label(exit);
        self.break_labels.pop();
        self.fb.free_regs_to(mark);
    }

    fn lower_break(&mut self) {
        if let Some(&target) = self.break_labels.last() {
            self.fb.jump(target);
        }
    }

    fn lower_return(&mut self, exprs: &'a [Expr]) {
        if exprs.is_empty() {
            self.fb.ret(self.undef_reg);
            return;
        }
        let mark = self.fb.reg_mark();
        if exprs.len() == 1 {
            let val = self.eval_multi_expr(&exprs[0]);
            self.fb.ret(val);
            self.fb.free_regs_to(mark);
            return;
        }
        let base = self.fb.alloc_reg_window(exprs.len() as u16);
        for (idx, expr) in exprs.iter().enumerate() {
            self.expr_into(expr, base + idx as Reg);
        }
        let extra = (exprs.len() - 1) as u16;
        let helper = self.fb.alloc_reg();
        let ignored = self.fb.alloc_reg();
        self.fb.load_global(helper, "$mret");
        self.fb.call(ignored, helper, self.undef_reg, base + 1, extra);
        self.fb.ret(base);
        self.fb.free_regs_to(mark);
    }
}

fn ipairs_target(exprs: &[Expr]) -> Option<&Expr> {
    let [expr] = exprs else {
        return None;
    };
    let Expr::Call(callee, args) = strip_parens(expr) else {
        return None;
    };
    let [arg] = args.as_slice() else {
        return None;
    };
    match strip_parens(callee) {
        Expr::Global(name) if name == "ipairs" && !arg.is_multi() => Some(arg),
        _ => None,
    }
}

fn static_step_num(step: Option<&Expr>) -> Option<f64> {
    let Some(expr) = step else {
        return Some(ONE);
    };
    match strip_parens(expr) {
        Expr::Num(n) => Some(*n),
        Expr::Unary(crate::ast::UnOp::Neg, inner) => {
            if let Expr::Num(n) = strip_parens(inner) {
                Some(-*n)
            } else {
                None
            }
        }
        _ => None,
    }
}
