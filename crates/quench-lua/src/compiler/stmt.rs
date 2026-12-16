//! Lua 5.4 statement and closure compilation.

use super::Compiler;
use super::scope::{ScopeKind, VarStorage};
use crate::ast::{Block, Expr, FuncBody, LocalAttr, Stmt};
use crate::error::LuaError;

/// How a compiled block's flow ends: it can fall through to the code after it, or it ends
/// (a `return`, or every path through it ends in one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Flow {
    Falls,
    Ends,
}
use quench_runtime::bytecode::{ConditionCompiler, Emit as _, Operations as _};
use quench_runtime::bytecode::{Pc, Register};

impl Compiler {
    /// Compiles a block's statements and returns how its flow ends.
    pub(super) fn compile_block_stmts(&mut self, stmts: &[Stmt]) -> Flow {
        let mut flow = Flow::Falls;
        for (index, stmt) in stmts.iter().enumerate() {
            match self.compile_stmt(stmt, stmts.get(index + 1)) {
                Ok(next_flow) => flow = next_flow,
                Err(err) => {
                    self.error = Some(err);
                    return Flow::Ends;
                }
            }
            // Statements after a `return` in the same block are not compiled.
            if matches!(stmt, Stmt::Return { .. }) {
                return Flow::Ends;
            }
        }
        flow
    }

    /// Compiles one statement and returns how its flow ends (a `return`, or a block that ends in one).
    fn compile_stmt(&mut self, stmt: &Stmt, next: Option<&Stmt>) -> Result<Flow, LuaError> {
        match stmt {
            Stmt::Do { body } => self.compile_scoped_block(body),
            Stmt::Assign { targets, values, .. } => {
                self.compile_assign(targets, values)?;
                Ok(Flow::Falls)
            }
            Stmt::Local { names, values, .. } => {
                self.compile_local_decl(names, values, next);
                Ok(Flow::Falls)
            }
            Stmt::LocalFunc { name, func } => {
                self.compile_local_func(name, func);
                Ok(Flow::Falls)
            }
            Stmt::FuncDecl { path, method, func } => {
                self.compile_func_decl(path, method.as_deref(), func)?;
                Ok(Flow::Falls)
            }
            Stmt::Call(call) => {
                let r = self.fn_mut().alloc_reg();
                self.compile_call_expr(call, r, false);
                self.fn_mut().next_reg = r;
                Ok(Flow::Falls)
            }
            Stmt::Return { values, .. } => {
                let close = self.fn_mut().close_slots_above(0);
                self.compile_return_stmt(values, &close);
                Ok(Flow::Ends)
            }
            _ => self.compile_control_stmt(stmt),
        }
    }

    /// Compiles a statement that branches, jumps or loops: a conditional, a jump or one of the loops.
    fn compile_control_stmt(&mut self, stmt: &Stmt) -> Result<Flow, LuaError> {
        match stmt {
            Stmt::Break(_) => self.compile_break().map(|()| Flow::Falls),
            Stmt::Label { name, span } => self.record_label(name, *span).map(|()| Flow::Falls),
            Stmt::Goto { name, span } => self.record_goto(name, *span).map(|()| Flow::Falls),
            Stmt::If { branches, else_block } => self.compile_if(branches, else_block.as_ref()),
            Stmt::While { cond, body } => {
                self.compile_while(cond, body);
                Ok(Flow::Falls)
            }
            Stmt::Repeat { body, cond } => {
                self.compile_repeat(body, cond);
                Ok(Flow::Falls)
            }
            Stmt::ForNum { var, start, stop, step, body, .. } => {
                self.compile_for_num(var, start, stop, step.as_ref(), body);
                Ok(Flow::Falls)
            }
            Stmt::ForIn { vars, iters, body, .. } => {
                self.compile_for_in(vars, iters, body);
                Ok(Flow::Falls)
            }
            _ => unreachable!("`compile_stmt` compiles the other statements itself"),
        }
    }

    fn compile_scoped_block(&mut self, body: &Block) -> Result<Flow, LuaError> {
        self.push_scope(ScopeKind::Block);
        let flow = self.compile_block_stmts(&body.stmts);
        match flow {
            Flow::Ends => self.pop_scope_unwind_only(),
            Flow::Falls => self.pop_scope(),
        }
        Ok(flow)
    }

    fn compile_if(
        &mut self,
        branches: &[(Expr, Block)],
        else_block: Option<&Block>,
    ) -> Result<Flow, LuaError> {
        let mut exit_jumps = Vec::new();
        let mut all_ends = else_block.is_some();
        for (i, (cond, body)) in branches.iter().enumerate() {
            let j_false = self.condition_exits(cond, false);
            let branch_term = self.compile_scoped_block(body)? == Flow::Ends;
            all_ends &= branch_term;
            if !branch_term && (else_block.is_some() || i + 1 < branches.len()) {
                exit_jumps.push(self.fn_mut().code.jump(Pc::UNPATCHED));
            }
            self.patch_exits(&j_false);
        }
        if let Some(blk) = else_block {
            all_ends &= self.compile_scoped_block(blk)? == Flow::Ends;
        }
        let end_pc = self.fn_mut().code.pc();
        for j in exit_jumps {
            self.fn_mut().code.patch_jump(j, end_pc);
        }
        Ok(if all_ends { Flow::Ends } else { Flow::Falls })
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
        use super::tables::InitialStorage;
        match super::tables::initial_storage(names, values, next) {
            Some(InitialStorage::Record) => {
                self.fn_mut().code.emit_make_object(regs[0]);
            }
            Some(InitialStorage::Sequence(length)) => self.emit_table_storage(regs[0], length),
            None if self.init_register_record(&regs, values) => {}
            None => self.eval_rhs_adjusted_into(&regs, values),
        }
        for (idx, ((name, attr), &storage)) in names.iter().zip(&storages).enumerate() {
            let is_close = *attr == LocalAttr::Close;
            let is_const = *attr == LocalAttr::Const || is_close;
            self.fn_mut().push_var(name.clone(), storage, is_const);
            if let VarStorage::Slot(slot) = storage {
                self.fn_mut()
                    .code
                    .emit_store_local(regs[idx], None, false, u32::from(slot));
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
                    .emit_store_local(reg, None, false, u32::from(slot));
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
                    .emit_store_local(tmp, None, false, u32::from(slot));
                self.fn_mut().next_reg = tmp;
            }
        }
    }

    fn compile_func_decl(
        &mut self,
        path: &[String],
        method: Option<&str>,
        func: &FuncBody,
    ) -> Result<(), LuaError> {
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
