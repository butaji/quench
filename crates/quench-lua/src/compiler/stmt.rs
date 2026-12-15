//! Lua 5.4 statement and closure compilation.

use super::Compiler;
use super::scope::VarStorage;
use crate::ast::{Block, Expr, FuncBody, LocalAttr, Stmt};
use quench_runtime::bytecode::{ConditionCompiler, Emit as _, Operations as _};
use quench_runtime::bytecode::{Pc, Register};

impl Compiler {
    pub(super) fn compile_block_stmts(&mut self, stmts: &[Stmt]) -> bool {
        let mut terminated = false;
        for (index, stmt) in stmts.iter().enumerate() {
            terminated = match stmt {
                Stmt::Return { values, .. } => {
                    let close = self.fn_mut().close_slots_above(0);
                    self.compile_return_stmt(values, &close);
                    return true;
                }
                _ => match self.compile_stmt(stmt, stmts.get(index + 1)) {
                    Ok(term) => term,
                    Err(err) => {
                        self.error = Some(err);
                        return true;
                    }
                },
            };
        }
        terminated
    }

    fn compile_stmt(&mut self, stmt: &Stmt, next: Option<&Stmt>) -> Result<bool, String> {
        match stmt {
            Stmt::Do { body } => self.compile_scoped_block(body),
            Stmt::Assign {
                targets, values, ..
            } => {
                self.compile_assign(targets, values)?;
                Ok(false)
            }
            Stmt::Local { names, values, .. } => {
                self.compile_local_decl(names, values, next);
                Ok(false)
            }
            Stmt::LocalFunc { name, func } => {
                self.compile_local_func(name, func);
                Ok(false)
            }
            Stmt::FuncDecl { path, method, func } => {
                self.compile_func_decl(path, method.as_deref(), func)?;
                Ok(false)
            }
            Stmt::Call(call) => {
                let r = self.fn_mut().alloc_reg();
                self.compile_call_expr(call, r, false);
                self.fn_mut().next_reg = r;
                Ok(false)
            }
            _ => self.compile_control_stmt(stmt),
        }
    }

    fn compile_control_stmt(&mut self, stmt: &Stmt) -> Result<bool, String> {
        match stmt {
            Stmt::If {
                branches,
                else_block,
            } => self.compile_if(branches, else_block.as_ref()),
            Stmt::While { cond, body } => {
                self.compile_while(cond, body);
                Ok(false)
            }
            Stmt::Repeat { body, cond } => {
                self.compile_repeat(body, cond);
                Ok(false)
            }
            Stmt::ForNum {
                var,
                start,
                stop,
                step,
                body,
                ..
            } => {
                self.compile_for_num(var, start, stop, step.as_ref(), body);
                Ok(false)
            }
            Stmt::ForIn {
                vars, iters, body, ..
            } => {
                self.compile_for_in(vars, iters, body);
                Ok(false)
            }
            _ => {
                self.compile_jump_stmt(stmt)?;
                Ok(false)
            }
        }
    }

    fn compile_jump_stmt(&mut self, stmt: &Stmt) -> Result<(), String> {
        match stmt {
            Stmt::Return { values, .. } => {
                let close = self.fn_mut().close_slots_above(0);
                    self.compile_return_stmt(values, &close);
                Ok(())
            }
            Stmt::Break(_) => self.compile_break(),
            Stmt::Label { name, span } => self.record_label(name, *span),
            Stmt::Goto { name, span } => self.record_goto(name, *span),
            _ => unreachable!("non-jump stmt handled earlier"),
        }
    }

    fn compile_scoped_block(&mut self, body: &Block) -> Result<bool, String> {
        self.push_scope(false);
        let term = self.compile_block_stmts(&body.stmts);
        if term {
            self.pop_scope_unwind_only();
        } else {
            self.pop_scope();
        }
        Ok(term)
    }

    fn compile_if(
        &mut self,
        branches: &[(Expr, Block)],
        else_block: Option<&Block>,
    ) -> Result<bool, String> {
        let mut exit_jumps = Vec::new();
        let mut all_terminated = else_block.is_some();
        for (i, (cond, body)) in branches.iter().enumerate() {
            let j_false = self.condition_exits(cond, false);
            let branch_term = self.compile_scoped_block(body)?;
            all_terminated &= branch_term;
            if !branch_term && (else_block.is_some() || i + 1 < branches.len()) {
                exit_jumps.push(self.fn_mut().code.jump(Pc::UNPATCHED));
            }
            self.patch_exits(&j_false);
        }
        if let Some(blk) = else_block {
            all_terminated &= self.compile_scoped_block(blk)?;
        }
        let end_pc = self.fn_mut().code.pc();
        for j in exit_jumps {
            self.fn_mut().code.patch_jump(j, end_pc);
        }
        Ok(all_terminated)
    }

    fn compile_local_decl(
        &mut self,
        names: &[(String, LocalAttr)],
        values: &[Expr],
        next: Option<&Stmt>,
    ) {
        let storages: Vec<VarStorage> = names
            .iter()
            .map(|(n, a)| self.fn_mut().alloc_var_storage(n, *a == LocalAttr::Close))
            .collect();
        let saved = self.fn_mut().next_reg;
        let regs = self.alloc_storage_eval_regs(&storages);
        if let Some(length) = super::tables::initial_extent(names, values, next) {
            self.emit_table_storage(regs[0], length);
        } else {
            self.eval_rhs_adjusted_into(&regs, values);
        }
        for (idx, ((name, attr), &storage)) in names.iter().zip(&storages).enumerate() {
            let is_close = *attr == LocalAttr::Close;
            let is_const = *attr == LocalAttr::Const || is_close;
            self.fn_mut().push_var(name.clone(), storage, is_const);
            if let VarStorage::Slot(slot) = storage {
                self.fn_mut()
                    .code
                    .emit_store_local(regs[idx], Register::from_raw(0), 0, u32::from(slot));
                if is_close {
                    self.fn_mut().mark_close_slot(slot);
                }
            }
        }
        self.fn_mut().next_reg = saved;
    }

    fn alloc_storage_eval_regs(&mut self, storages: &[VarStorage]) -> Vec<Register> {
        storages
            .iter()
            .map(|&s| match s {
                VarStorage::Reg(r) => r,
                VarStorage::Slot(_) => self.fn_mut().alloc_reg(),
            })
            .collect()
    }

    pub(super) fn compile_local_assign_storages(
        &mut self,
        storages: &[VarStorage],
        values: &[Expr],
    ) {
        let saved = self.fn_mut().next_reg;
        let regs = self.alloc_storage_eval_regs(storages);
        self.eval_rhs_adjusted_into(&regs, values);
        for (&storage, &reg) in storages.iter().zip(&regs) {
            if let VarStorage::Slot(slot) = storage {
                self.fn_mut()
                    .code
                    .emit_store_local(reg, Register::from_raw(0), 0, u32::from(slot));
            }
        }
        self.fn_mut().next_reg = saved;
    }

    fn compile_local_func(&mut self, name: &str, func: &FuncBody) {
        let fid = self.prog.reserve_function();
        let storage = self.fn_mut().alloc_var_storage(name, false);
        self.fn_mut().push_var(name.to_owned(), storage, false);
        self.compile_reserved_func_body(fid, func, name);
        match storage {
            VarStorage::Reg(r) => {
                self.fn_mut().code.emit_make_closure(r, fid);
            }
            VarStorage::Slot(slot) => {
                let tmp = self.fn_mut().alloc_reg();
                self.fn_mut().code.emit_make_closure(tmp, fid);
                self.fn_mut()
                    .code
                    .emit_store_local(tmp, Register::from_raw(0), 0, u32::from(slot));
                self.fn_mut().next_reg = tmp;
            }
        }
    }

    fn compile_func_decl(
        &mut self,
        path: &[String],
        method: Option<&str>,
        func: &FuncBody,
    ) -> Result<(), String> {
        let saved = self.fn_mut().next_reg;
        if let Some(m) = method {
            let mut body = func.clone();
            body.params.insert(0, "self".to_owned());
            let cl_reg = self.fn_mut().alloc_reg();
            let fid = self.compile_func_body(&body, m);
            self.fn_mut().code.emit_make_closure(cl_reg, fid);
            let tbl = self.resolve_func_path(path);
            let atom = self.prog.intern(m);
            let site = self.prog.next_cache_site();
            self.fn_mut().code.emit_set_field(cl_reg, tbl, site, atom);
            self.fn_mut().next_reg = saved;
            return Ok(());
        }
        let fn_name = path.last().map_or("fn", String::as_str);
        let fid = self.compile_func_body(func, fn_name);
        let cl_reg = self.fn_mut().alloc_reg();
        self.fn_mut().code.emit_make_closure(cl_reg, fid);
        if path.len() == 1 {
            self.store_named_var(&path[0], cl_reg)?;
        } else {
            let tbl = self.resolve_func_path(&path[..path.len() - 1]);
            let atom = self.prog.intern(path.last().expect("non-empty path"));
            let site = self.prog.next_cache_site();
            self.fn_mut().code.emit_set_field(cl_reg, tbl, site, atom);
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
            self.fn_mut().code.get_field(tbl, tbl, site, atom);
        }
        tbl
    }
}
