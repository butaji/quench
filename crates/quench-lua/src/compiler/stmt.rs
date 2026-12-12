//! Lua 5.4 statement and closure compilation.

use super::Compiler;
use super::scope::VarStorage;
use crate::ast::{Block, Expr, FuncBody, LocalAttr, Stmt};
use quench_runtime::bytecode::{RETURN_MODE_SINGLE, Register};
use quench_runtime::bytecode::{Emit as _, Operations as _};

impl Compiler {
    pub(super) fn compile_block_stmts(&mut self, stmts: &[Stmt]) -> bool {
        let mut terminated = false;
        for (idx, stmt) in stmts.iter().enumerate() {
            terminated = match stmt {
                Stmt::Return { values, .. } => {
                    self.compile_return_flow(values);
                    return true;
                }
                Stmt::Local { names, values, .. }
                    if self.try_compile_record_local(names, values, &stmts[idx + 1..]) =>
                {
                    false
                }
                _ => match self.compile_stmt(stmt) {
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

    fn try_compile_record_local(
        &mut self,
        names: &[(String, LocalAttr)],
        values: &[Expr],
        rest: &[Stmt],
    ) -> bool {
        if names.len() != 1 || values.len() != 1 {
            return false;
        }
        let (name, attr) = &names[0];
        let mixed_fields = super::tables::pure_named_table_fields(&values[0])
            .filter(|_| super::tables::is_indexed_table_local(name, rest));
        let empty_record = super::tables::is_empty_table_expr(&values[0])
            && super::tables::is_record_empty_table(name, rest);
        if mixed_fields.is_none() && !empty_record {
            return false;
        }
        let is_close = *attr == LocalAttr::Close;
        let is_const = *attr == LocalAttr::Const || is_close;
        let storage = self.fn_mut().alloc_var_storage(name, is_close);
        self.emit_specialized_table_init(storage, mixed_fields, is_close);
        self.fn_mut().push_var(name.clone(), storage, is_const);
        true
    }

    fn emit_specialized_table_init(
        &mut self,
        storage: VarStorage,
        mixed_fields: Option<&[crate::ast::TableField]>,
        is_close: bool,
    ) {
        match storage {
            VarStorage::Reg(r) => match mixed_fields {
                Some(fields) => self.compile_mixed_table(fields, r),
                None => {
                    self.fn_mut().code.emit_make_object(r);
                }
            },
            VarStorage::Slot(slot) => {
                let tmp = self.fn_mut().alloc_reg();
                match mixed_fields {
                    Some(fields) => self.compile_mixed_table(fields, tmp),
                    None => {
                        self.fn_mut().code.emit_make_object(tmp);
                    }
                }
                self.fn_mut()
                    .code
                    .emit_store_local(tmp, 0, 0, u32::from(slot));
                self.fn_mut().next_reg = tmp;
                if is_close {
                    self.fn_mut().mark_close_slot(slot);
                }
            }
        }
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
            self.fn_mut().code.emit_load_const(undef, cu);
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
            self.fn_mut().code.emit_return(regs[0], RETURN_MODE_SINGLE);
            return;
        }
        let helper = self.fn_mut().alloc_reg();
        let undef = self.fn_mut().alloc_reg();
        self.emit_load_helper(super::scope::HELPER_RET, helper);
        let cu = self.prog.const_undefined();
        self.fn_mut().code.emit_load_const(undef, cu);
        let base = self.fn_mut().alloc_regs(regs.len() as u16);
        for (i, &r) in regs.iter().enumerate() {
            self.fn_mut().code.emit_move(base + i as u16, r);
        }
        self.emit_direct_call(helper, undef, base, regs.len() as u16, 0, true);
    }

    fn compile_stmt(&mut self, stmt: &Stmt) -> Result<bool, String> {
        match stmt {
            Stmt::Do { body } => self.compile_scoped_block(body),
            Stmt::Assign {
                targets, values, ..
            } => {
                self.compile_assign(targets, values)?;
                Ok(false)
            }
            Stmt::Local { names, values, .. } => {
                self.compile_local_decl(names, values);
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
                self.compile_return_flow(values);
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
            let mut false_jumps = Vec::new();
            self.emit_branch(false, cond, &mut false_jumps);
            let branch_term = self.compile_scoped_block(body)?;
            all_terminated &= branch_term;
            if !branch_term && (else_block.is_some() || i + 1 < branches.len()) {
                exit_jumps.push(self.fn_mut().code.jump(0));
            }
            let next_pc = self.fn_mut().code.pc();
            self.patch_all(&false_jumps, next_pc);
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

    fn compile_local_decl(&mut self, names: &[(String, LocalAttr)], values: &[Expr]) {
        let storages: Vec<VarStorage> = names
            .iter()
            .map(|(n, a)| self.fn_mut().alloc_var_storage(n, *a == LocalAttr::Close))
            .collect();
        let saved = self.fn_mut().next_reg;
        let regs = self.alloc_storage_eval_regs(&storages);
        self.eval_rhs_adjusted_into(&regs, values);
        for (idx, ((name, attr), &storage)) in names.iter().zip(&storages).enumerate() {
            let is_close = *attr == LocalAttr::Close;
            let is_const = *attr == LocalAttr::Const || is_close;
            self.fn_mut().push_var(name.clone(), storage, is_const);
            if let VarStorage::Slot(slot) = storage {
                self.fn_mut()
                    .code
                    .emit_store_local(regs[idx], 0, 0, u32::from(slot));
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
                    .emit_store_local(reg, 0, 0, u32::from(slot));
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
                    .emit_store_local(tmp, 0, 0, u32::from(slot));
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
