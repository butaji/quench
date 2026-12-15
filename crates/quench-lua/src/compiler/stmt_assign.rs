//! Lua 5.4 assignment target evaluation, RHS multi-value adjustment, and variable stores.

use super::Compiler;
use super::expr::peel_parens;
use super::scope::{Helper, VarLookup, resolve_var};
use crate::ast::{BinOp, Expr, LValue};
use crate::error::{LuaError, LuaErrorKind};
use quench_runtime::bytecode::Emit as _;
use quench_runtime::bytecode::{Atom, ImmediateLayout, Operand, Register};

enum EvalLValue {
    Name(String),
    Field { table: Register, key: String },
    Index { table: Register, key: Register },
}

fn expr_writes_dst_early(expr: &Expr) -> bool {
    matches!(
        peel_parens(expr),
        Expr::Binary {
            op: BinOp::And | BinOp::Or,
            ..
        } | Expr::Table { .. }
    )
}

impl Compiler {
    pub(super) fn compile_assign(
        &mut self,
        targets: &[LValue],
        values: &[Expr],
    ) -> Result<(), LuaError> {
        if targets.len() == 1
            && values.len() == 1
            && self.try_single_assign(&targets[0], &values[0])?
        {
            return Ok(());
        }
        let saved = self.fn_mut().next_reg;
        let eval_lhs: Vec<EvalLValue> = targets
            .iter()
            .map(|lv| self.eval_assign_target(lv))
            .collect();
        let regs = self.eval_rhs_adjusted(targets.len(), values);
        for (lhs, val_reg) in eval_lhs.iter().zip(regs.iter()).rev() {
            self.store_eval_target(lhs, *val_reg)?;
        }
        self.fn_mut().next_reg = saved;
        Ok(())
    }

    fn try_single_assign(&mut self, target: &LValue, value: &Expr) -> Result<bool, LuaError> {
        match target {
            LValue::Name { name, .. } => {
                if let VarLookup::Reg { reg, is_const } =
                    resolve_var(&mut self.fn_stack, name, &mut self.prog)
                {
                    if is_const {
                        return Err(LuaError::unlocated(LuaErrorKind::ConstAssign(name.clone())));
                    }
                    if !expr_writes_dst_early(value) {
                        self.compile_expr_single(value, reg);
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            LValue::Field { table, key, .. } => {
                let saved = self.fn_mut().next_reg;
                let t = self.compile_expr_to_reg(table);
                let v = self.compile_expr_to_reg(value);
                let atom = self.prog.intern(key);
                let site = self.prog.next_cache_site();
                self.fn_mut().code.emit_set_field(v, t, site, atom);
                self.fn_mut().next_reg = saved;
                Ok(true)
            }
            LValue::Index { table, key, .. } => {
                let saved = self.fn_mut().next_reg;
                let t = self.compile_expr_to_reg(table);
                let k = self.compile_expr_to_reg(key);
                let v = self.compile_expr_to_reg(value);
                self.fn_mut().code.emit_set_index(v, t, k, false);
                self.fn_mut().next_reg = saved;
                Ok(true)
            }
        }
    }

    fn eval_assign_target(&mut self, lv: &LValue) -> EvalLValue {
        match lv {
            LValue::Name { name, .. } => EvalLValue::Name(name.clone()),
            LValue::Field { table, key, .. } => {
                let t = self.fn_mut().alloc_reg();
                self.compile_expr_single(table, t);
                EvalLValue::Field {
                    table: t,
                    key: key.clone(),
                }
            }
            LValue::Index { table, key, .. } => {
                let t = self.fn_mut().alloc_reg();
                let k = self.fn_mut().alloc_reg();
                self.compile_expr_single(table, t);
                self.compile_expr_single(key, k);
                EvalLValue::Index { table: t, key: k }
            }
        }
    }

    fn store_eval_target(&mut self, lhs: &EvalLValue, val_reg: Register) -> Result<(), LuaError> {
        match lhs {
            EvalLValue::Name(name) => self.store_named_var(name, val_reg)?,
            EvalLValue::Field { table, key } => {
                let atom = self.prog.intern(key);
                let site = self.prog.next_cache_site();
                self.fn_mut()
                    .code
                    .emit_set_field(val_reg, *table, site, atom);
            }
            EvalLValue::Index { table, key } => {
                self.fn_mut().code.emit_set_index(val_reg, *table, *key, false);
            }
        }
        Ok(())
    }

    pub(super) fn store_named_var(&mut self, name: &str, val_reg: Register) -> Result<(), LuaError> {
        let loc = resolve_var(&mut self.fn_stack, name, &mut self.prog);
        match loc {
            VarLookup::Reg { is_const: true, .. }
            | VarLookup::Local { is_const: true, .. }
            | VarLookup::Capture { is_const: true, .. } => {
                return Err(LuaError::unlocated(LuaErrorKind::ConstAssign(name.to_owned())));
            }
            VarLookup::Reg { reg, .. } => {
                if reg != val_reg {
                    self.fn_mut().code.emit_move(reg, val_reg);
                }
            }
            VarLookup::Local { slot, .. } => {
                self.fn_mut()
                    .code
                    .emit_store_local(val_reg, None, false, u32::from(slot));
            }
            VarLookup::Capture { depth, slot, .. } => {
                let imm = ImmediateLayout::capture_immediate(usize::from(depth), slot);
                self.fn_mut().code.emit_store_capture(val_reg, imm);
            }
            VarLookup::EnvLocal { slot, atom } => self.store_env_field(val_reg, None, slot, atom),
            VarLookup::EnvCapture { depth, slot, atom } => {
                self.store_env_field(val_reg, Some(depth), slot, atom);
            }
        }
        Ok(())
    }

    fn store_env_field(&mut self, val_reg: Register, depth: Option<u16>, slot: u16, atom: Atom) {
        let saved = self.fn_mut().next_reg;
        let env_r = self.fn_mut().alloc_reg();
        let site = self.prog.next_cache_site();
        match depth {
            None => self
                .fn_mut()
                .code
                .emit_load_local(env_r, 0, 0, u32::from(slot)),
            Some(d) => {
                let imm = ImmediateLayout::capture_immediate(usize::from(d), slot);
                self.fn_mut().code.emit_load_capture(env_r, imm)
            }
        };
        self.fn_mut()
            .code
            .emit_set_field(val_reg, env_r, site, atom);
        self.fn_mut().next_reg = saved;
    }

    fn eval_rhs_adjusted(&mut self, target_count: usize, values: &[Expr]) -> Vec<Register> {
        let regs: Vec<Register> = (0..target_count)
            .map(|_| self.fn_mut().alloc_reg())
            .collect();
        self.eval_rhs_adjusted_into(&regs, values);
        regs
    }

    pub(super) fn eval_rhs_adjusted_into(&mut self, regs: &[Register], values: &[Expr]) {
        if values.is_empty() {
            let cu = self.prog.const_undefined();
            for &r in regs {
                self.fn_mut().code.emit_load_const(r, cu);
            }
            return;
        }
        let assigned = values.len().min(regs.len());
        let tail_multival =
            values.len() < regs.len() && values.last().is_some_and(Expr::is_multival);
        let prefix = if tail_multival {
            assigned - 1
        } else {
            assigned
        };
        for i in 0..prefix {
            self.compile_expr_single(&values[i], regs[i]);
        }
        if tail_multival {
            self.fill_trailing_multival(&values[assigned - 1], &regs[assigned - 1..]);
        } else {
            let cu = self.prog.const_undefined();
            for &r in &regs[assigned..] {
                self.fn_mut().code.emit_load_const(r, cu);
            }
        }
        let discard = self.fn_mut().alloc_reg();
        for extra_expr in &values[assigned..] {
            self.compile_expr_single(extra_expr, discard);
        }
    }

    fn fill_trailing_multival(&mut self, tail_expr: &Expr, regs: &[Register]) {
        match tail_expr {
            Expr::Call(call) => {
                let saved = self.fn_mut().next_reg;
                let helper = self.fn_mut().alloc_reg();
                const SINGLE_EXTRA_TARGET_COUNT: usize = 2;
                if regs.len() == SINGLE_EXTRA_TARGET_COUNT {
                    self.emit_load_helper(Helper::TakeExtra1, helper);
                    self.compile_call_expr(call, regs[0], false);
                    self.emit_direct_call(helper, Register::from_raw(0), 0, regs[1], false);
                } else {
                    let extra = self.fn_mut().alloc_reg();
                    self.emit_load_helper(Helper::TakeExtra, helper);
                    self.compile_call_expr(call, regs[0], false);
                    self.emit_direct_call(helper, Register::from_raw(0), 0, extra, false);
                    let idx_r = self.fn_mut().alloc_reg();
                    for (offset, &r) in regs[1..].iter().enumerate() {
                        let ci = self.prog.const_exact_int(offset as i64);
                        self.fn_mut().code.emit_load_const(idx_r, ci);
                        self.fn_mut().code.emit_get_index(
                            r,
                            Operand::register(extra).0,
                            Operand::register(idx_r).0,
                        );
                    }
                }
                self.fn_mut().next_reg = saved;
            }
            Expr::Vararg(_) => self.fill_trailing_vararg(regs),
            Expr::Nil(..)
            | Expr::Bool(..)
            | Expr::Int(..)
            | Expr::Float(..)
            | Expr::Str(..)
            | Expr::Name(..)
            | Expr::Paren(..)
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Table { .. }
            | Expr::Function(..)
            | Expr::Field { .. }
            | Expr::Index { .. } => unreachable!("is_multival checked"),
        }
    }

    fn fill_trailing_vararg(&mut self, regs: &[Register]) {
        let saved = self.fn_mut().next_reg;
        let idx_r = self.fn_mut().alloc_reg();
        for (offset, &r) in regs.iter().enumerate() {
            let ci = self.prog.const_exact_int(offset as i64);
            self.fn_mut().code.emit_load_const(idx_r, ci);
            self.emit_vararg_element(r, idx_r);
        }
        self.fn_mut().next_reg = saved;
    }
}
