//! Lua 5.4 statement, assignment, and closure compilation.

use super::Compiler;
use super::scope::{HELPER_TAKE_EXTRA, VarLookup, resolve_var};
use crate::ast::{Block, Expr, FuncBody, LValue, LocalAttr, Stmt};
use quench_runtime::bytecode::{ImmediateLayout, Op, Register};

enum EvalLValue {
    Name(String),
    Field { table: Register, key: String },
    Index { table: Register, key: Register },
}

impl Compiler {
    pub(super) fn compile_block_stmts(&mut self, stmts: &[Stmt]) -> bool {
        for stmt in stmts {
            match stmt {
                Stmt::Return { values, .. } => {
                    self.compile_return_flow(values);
                    return true;
                }
                _ => {
                    if let Err(err) = self.compile_stmt(stmt) {
                        self.error = Some(err);
                        return true;
                    }
                }
            }
        }
        false
    }

    fn compile_return_flow(&mut self, values: &[Expr]) {
        let close_slots = self.fn_mut().close_slots_above(0);
        if close_slots.is_empty() {
            self.compile_return_stmt(values, true);
            return;
        }
        let saved = self.fn_mut().next_reg;
        if super::calls::has_trailing_multival(values) {
            let arr_reg = self.fn_mut().alloc_reg();
            self.build_packed_call_args(None, values, arr_reg);
            self.emit_close_list(&close_slots);
            let helper = self.fn_mut().alloc_reg();
            let undef = self.fn_mut().alloc_reg();
            self.emit_load_helper(super::scope::HELPER_RET_SPREAD, helper);
            let cu = self.prog.const_undefined();
            self.fn_mut().emit(Op::LoadConst, undef, 0, 0, cu);
            self.emit_direct_call(helper, undef, arr_reg, 1, 0, true);
            self.fn_mut().next_reg = saved;
            return;
        }
        let regs = self.eval_rhs_regs_for_ret(values);
        self.emit_close_list(&close_slots);
        self.emit_ret_from_evaluated(&regs);
        self.fn_mut().next_reg = saved;
    }

    fn eval_rhs_regs_for_ret(&mut self, values: &[Expr]) -> Vec<Register> {
        values
            .iter()
            .map(|e| {
                let r = self.fn_mut().alloc_reg();
                self.compile_expr_single(e, r);
                r
            })
            .collect()
    }

    fn emit_ret_from_evaluated(&mut self, regs: &[Register]) {
        if regs.len() == 1 {
            self.fn_mut().emit(Op::Return, regs[0], 0, 0, 0);
            return;
        }
        let helper = self.fn_mut().alloc_reg();
        let undef = self.fn_mut().alloc_reg();
        self.emit_load_helper(super::scope::HELPER_RET, helper);
        let cu = self.prog.const_undefined();
        self.fn_mut().emit(Op::LoadConst, undef, 0, 0, cu);
        let base = self.fn_mut().alloc_regs(regs.len() as u16);
        for (i, &r) in regs.iter().enumerate() {
            self.fn_mut().emit(Op::Move, base + i as u16, r, 0, 0);
        }
        self.emit_direct_call(helper, undef, base, regs.len() as u16, 0, true);
    }

    fn compile_stmt(&mut self, stmt: &Stmt) -> Result<(), String> {
        match stmt {
            Stmt::Do { body } => self.compile_scoped_block(body),
            Stmt::Assign { targets, values, .. } => self.compile_assign(targets, values),
            Stmt::Local { names, values, .. } => {
                self.compile_local_decl(names, values);
                Ok(())
            }
            Stmt::LocalFunc { name, func } => {
                self.compile_local_func(name, func);
                Ok(())
            }
            Stmt::FuncDecl { path, method, func } => {
                self.compile_func_decl(path, method.as_deref(), func)
            }
            Stmt::Call(call) => {
                let r = self.fn_mut().alloc_reg();
                self.compile_call_expr(call, r, false);
                self.fn_mut().next_reg = r;
                Ok(())
            }
            _ => self.compile_control_stmt(stmt),
        }
    }

    fn compile_control_stmt(&mut self, stmt: &Stmt) -> Result<(), String> {
        match stmt {
            Stmt::If { branches, else_block } => self.compile_if(branches, else_block.as_ref()),
            Stmt::While { cond, body } => {
                self.compile_while(cond, body);
                Ok(())
            }
            Stmt::Repeat { body, cond } => {
                self.compile_repeat(body, cond);
                Ok(())
            }
            Stmt::ForNum { var, start, stop, step, body, .. } => {
                self.compile_for_num(var, start, stop, step.as_ref(), body);
                Ok(())
            }
            Stmt::ForIn { vars, iters, body, .. } => {
                self.compile_for_in(vars, iters, body);
                Ok(())
            }
            _ => self.compile_jump_stmt(stmt),
        }
    }

    fn compile_jump_stmt(&mut self, stmt: &Stmt) -> Result<(), String> {
        match stmt {
            Stmt::Return { values, .. } => {
                self.compile_return_flow(values);
                Ok(())
            }
            Stmt::Break(_) => self.compile_break(),
            Stmt::Label { name, span } => self.record_label(name, *span),
            Stmt::Goto { name, span } => self.record_goto(name, *span),
            _ => unreachable!("non-jump stmt handled earlier"),
        }
    }

    fn compile_scoped_block(&mut self, body: &Block) -> Result<(), String> {
        self.push_scope(false);
        let term = self.compile_block_stmts(&body.stmts);
        if term {
            self.pop_scope_unwind_only();
        } else {
            self.pop_scope();
        }
        Ok(())
    }

    fn compile_if(
        &mut self,
        branches: &[(Expr, Block)],
        else_block: Option<&Block>,
    ) -> Result<(), String> {
        let mut exit_jumps = Vec::new();
        for (cond, body) in branches {
            let cond_reg = self.fn_mut().alloc_reg();
            self.compile_expr_single(cond, cond_reg);
            let j_false = self.emit_jump_false(cond_reg, 0);
            self.fn_mut().next_reg = cond_reg;
            self.compile_scoped_block(body)?;
            exit_jumps.push(self.fn_mut().emit(Op::Jump, 0, 0, 0, 0));
            let next_pc = self.fn_mut().current_pc();
            self.fn_mut().patch_jump(j_false, next_pc);
        }
        if let Some(blk) = else_block {
            self.compile_scoped_block(blk)?;
        }
        let end_pc = self.fn_mut().current_pc();
        for j in exit_jumps {
            self.fn_mut().patch_jump(j, end_pc);
        }
        Ok(())
    }

    fn compile_local_decl(&mut self, names: &[(String, LocalAttr)], values: &[Expr]) {
        let saved = self.fn_mut().next_reg;
        let regs = self.eval_rhs_adjusted(names.len(), values);
        for (idx, (name, attr)) in names.iter().enumerate() {
            let is_close = *attr == LocalAttr::Close;
            let slot = self.fn_mut().declare_var(
                name.clone(),
                *attr == LocalAttr::Const || is_close,
                None,
            );
            self.fn_mut().emit(Op::StoreLocal, regs[idx], 0, 0, u32::from(slot));
            if is_close {
                self.fn_mut().mark_close_slot(slot);
            }
        }
        self.fn_mut().next_reg = saved;
    }

    pub(super) fn compile_local_assign_into(&mut self, slots: &[u16], values: &[Expr]) {
        let saved = self.fn_mut().next_reg;
        let regs = self.eval_rhs_adjusted(slots.len(), values);
        for (idx, &slot) in slots.iter().enumerate() {
            self.fn_mut().emit(Op::StoreLocal, regs[idx], 0, 0, u32::from(slot));
        }
        self.fn_mut().next_reg = saved;
    }

    fn compile_local_func(&mut self, name: &str, func: &FuncBody) {
        let fid = self.prog.reserve_function();
        let slot = self.fn_mut().declare_var(name.to_owned(), false, Some(fid));
        self.compile_reserved_func_body(fid, func, name);
        let tmp = self.fn_mut().alloc_reg();
        self.fn_mut().emit(Op::MakeClosure, tmp, 0, 0, fid);
        self.fn_mut().emit(Op::StoreLocal, tmp, 0, 0, u32::from(slot));
        self.fn_mut().next_reg = tmp;
    }

    fn compile_func_decl(
        &mut self,
        path: &[String],
        method: Option<&str>,
        func: &FuncBody,
    ) -> Result<(), String> {
        let saved = self.fn_mut().next_reg;
        let base_expr = if let Some(m) = method {
            let mut body = func.clone();
            body.params.insert(0, "self".to_owned());
            let cl_reg = self.fn_mut().alloc_reg();
            let fid = self.compile_func_body(&body, m);
            self.fn_mut().emit(Op::MakeClosure, cl_reg, 0, 0, fid);
            let tbl = self.resolve_func_path(path);
            let atom = self.prog.intern(m);
            let site = self.prog.next_cache_site();
            self.fn_mut().emit(Op::SetField, cl_reg, tbl, site, atom);
            self.fn_mut().next_reg = saved;
            return Ok(());
        } else {
            func.clone()
        };
        let fn_name = path.last().map_or("fn", String::as_str);
        let fid = self.compile_func_body(&base_expr, fn_name);
        let cl_reg = self.fn_mut().alloc_reg();
        self.fn_mut().emit(Op::MakeClosure, cl_reg, 0, 0, fid);
        if path.len() == 1 {
            self.store_named_var(&path[0], cl_reg)?;
        } else {
            let tbl = self.resolve_func_path(&path[..path.len() - 1]);
            let atom = self.prog.intern(path.last().expect("non-empty path"));
            let site = self.prog.next_cache_site();
            self.fn_mut().emit(Op::SetField, cl_reg, tbl, site, atom);
        }
        self.fn_mut().next_reg = saved;
        Ok(())
    }

    fn resolve_func_path(&mut self, path: &[String]) -> Register {
        let tbl = self.fn_mut().alloc_reg();
        self.compile_load_var(&path[0], tbl);
        for field in &path[1..] {
            let atom = self.prog.intern(field);
            let site = self.prog.next_cache_site();
            self.fn_mut().emit(Op::GetField, tbl, tbl, site, atom);
        }
        tbl
    }

    fn compile_assign(&mut self, targets: &[LValue], values: &[Expr]) -> Result<(), String> {
        let saved = self.fn_mut().next_reg;
        let eval_lhs: Vec<EvalLValue> = targets.iter().map(|lv| self.eval_assign_target(lv)).collect();
        let regs = self.eval_rhs_adjusted(targets.len(), values);
        for (lhs, val_reg) in eval_lhs.iter().zip(regs.iter()).rev() {
            self.store_eval_target(lhs, *val_reg)?;
        }
        self.fn_mut().next_reg = saved;
        Ok(())
    }

    fn eval_assign_target(&mut self, lv: &LValue) -> EvalLValue {
        match lv {
            LValue::Name { name, .. } => EvalLValue::Name(name.clone()),
            LValue::Field { table, key, .. } => {
                let t = self.fn_mut().alloc_reg();
                self.compile_expr_single(table, t);
                EvalLValue::Field { table: t, key: key.clone() }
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

    fn store_eval_target(&mut self, lhs: &EvalLValue, val_reg: Register) -> Result<(), String> {
        match lhs {
            EvalLValue::Name(name) => self.store_named_var(name, val_reg)?,
            EvalLValue::Field { table, key } => {
                let atom = self.prog.intern(key);
                let site = self.prog.next_cache_site();
                self.fn_mut().emit(Op::SetField, val_reg, *table, site, atom);
            }
            EvalLValue::Index { table, key } => {
                self.fn_mut().emit(Op::SetIndex, val_reg, *table, *key, 0);
            }
        }
        Ok(())
    }

    fn store_named_var(&mut self, name: &str, val_reg: Register) -> Result<(), String> {
        let loc = resolve_var(&mut self.fn_stack, self.cur_fn, name, true, &mut self.prog);
        match loc {
            VarLookup::Local { is_const: true, .. } | VarLookup::Capture { is_const: true, .. } => {
                return Err(format!("attempt to assign to const variable '{name}'"));
            }
            VarLookup::Local { slot, .. } => {
                self.fn_mut().emit(Op::StoreLocal, val_reg, 0, 0, u32::from(slot));
            }
            VarLookup::Capture { depth, slot, .. } => {
                let imm = ImmediateLayout::capture_immediate(usize::from(depth), slot);
                self.fn_mut().emit(Op::StoreCapture, val_reg, 0, 0, imm);
            }
            VarLookup::EnvLocal { slot, atom } => {
                let saved = self.fn_mut().next_reg;
                let env_r = self.fn_mut().alloc_reg();
                let site = self.prog.next_cache_site();
                self.fn_mut().emit(Op::LoadLocal, env_r, 0, 0, u32::from(slot));
                self.fn_mut().emit(Op::SetField, val_reg, env_r, site, atom);
                self.fn_mut().next_reg = saved;
            }
            VarLookup::EnvCapture { depth, slot, atom } => {
                let saved = self.fn_mut().next_reg;
                let env_r = self.fn_mut().alloc_reg();
                let imm = ImmediateLayout::capture_immediate(usize::from(depth), slot);
                let site = self.prog.next_cache_site();
                self.fn_mut().emit(Op::LoadCapture, env_r, 0, 0, imm);
                self.fn_mut().emit(Op::SetField, val_reg, env_r, site, atom);
                self.fn_mut().next_reg = saved;
            }
        }
        Ok(())
    }

    fn eval_rhs_adjusted(&mut self, target_count: usize, values: &[Expr]) -> Vec<Register> {
        let mut regs = Vec::with_capacity(target_count);
        for _ in 0..target_count {
            regs.push(self.fn_mut().alloc_reg());
        }
        if values.is_empty() {
            let cu = self.prog.const_undefined();
            for &r in &regs {
                self.fn_mut().emit(Op::LoadConst, r, 0, 0, cu);
            }
            return regs;
        }
        let assigned = values.len().min(target_count);
        let tail_multival =
            values.len() < target_count && values.last().is_some_and(Expr::is_multival);
        let prefix = if tail_multival { assigned - 1 } else { assigned };
        for i in 0..prefix {
            self.compile_expr_single(&values[i], regs[i]);
        }
        if tail_multival {
            self.fill_trailing_multival(&values[assigned - 1], &regs[assigned - 1..]);
        } else {
            let cu = self.prog.const_undefined();
            for &r in &regs[assigned..] {
                self.fn_mut().emit(Op::LoadConst, r, 0, 0, cu);
            }
        }
        let discard = self.fn_mut().alloc_reg();
        for extra_expr in &values[assigned..] {
            self.compile_expr_single(extra_expr, discard);
        }
        regs
    }

    fn fill_trailing_multival(&mut self, tail_expr: &Expr, regs: &[Register]) {
        match tail_expr {
            Expr::Call(call) => {
                let saved = self.fn_mut().next_reg;
                let helper = self.fn_mut().alloc_reg();
                let undef = self.fn_mut().alloc_reg();
                let extra = self.fn_mut().alloc_reg();
                self.emit_load_helper(HELPER_TAKE_EXTRA, helper);
                let cu = self.prog.const_undefined();
                self.fn_mut().emit(Op::LoadConst, undef, 0, 0, cu);
                self.compile_call_expr(call, regs[0], false);
                self.emit_direct_call(helper, undef, 0, 0, extra, false);
                let idx_r = self.fn_mut().alloc_reg();
                for (offset, &r) in regs[1..].iter().enumerate() {
                    let ci = self.prog.const_exact_int(offset as i64);
                    self.fn_mut().emit(Op::LoadConst, idx_r, 0, 0, ci);
                    self.fn_mut().emit(Op::GetIndex, r, extra, idx_r, 0);
                }
                self.fn_mut().next_reg = saved;
            }
            Expr::Vararg(_) => {
                let saved = self.fn_mut().next_reg;
                let arr = self.fn_mut().alloc_reg();
                let idx_r = self.fn_mut().alloc_reg();
                self.emit_load_vararg_slot(arr);
                for (offset, &r) in regs.iter().enumerate() {
                    let ci = self.prog.const_exact_int(offset as i64);
                    self.fn_mut().emit(Op::LoadConst, idx_r, 0, 0, ci);
                    self.fn_mut().emit(Op::GetIndex, r, arr, idx_r, 0);
                }
                self.fn_mut().next_reg = saved;
            }
            _ => unreachable!("is_multival checked"),
        }
    }
}
