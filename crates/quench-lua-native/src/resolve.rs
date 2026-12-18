//! Lexical scope, upvalue capture, global, and literal resolution from Lua AST to indexed HIR.

use quench_lua::ast::{Block, CallExpr, Expr, FuncBody, LValue, Stmt, TableField, UnOp};
use rustc_hash::FxHashMap;

use crate::hir::*;

struct ScopeFrame {
    names: Vec<(String, LocalId)>,
}

pub(crate) struct FuncDraft {
    pub(crate) parent: Option<usize>,
    pub(crate) params: Vec<LocalId>,
    pub(crate) num_locals: usize,
    pub(crate) local_reassigned: Vec<u8>,
    pub(crate) local_captured: Vec<u8>,
    pub(crate) upvals: Vec<UpvalCapture>,
    upval_names: Vec<String>,
    scopes: Vec<ScopeFrame>,
}

pub(crate) struct Resolver {
    pub(crate) funcs: Vec<FuncDraft>,
    pub(crate) func_bodies: Vec<Option<IrBlock>>,
    pub(crate) strings: Vec<Vec<u8>>,
    str_map: FxHashMap<Vec<u8>, StrId>,
    pub(crate) global_names: Vec<String>,
    pub(crate) global_mutated: Vec<u8>,
    global_map: FxHashMap<String, GlobalId>,
    pub(crate) num_table_sites: usize,
}

pub fn lower_to_hir(block: &Block) -> ProgramHir {
    let mut res = Resolver::new();
    let root_id = res.alloc_func(None, &[]);
    let root_body = res.lower_block(root_id, block);
    res.func_bodies[root_id] = Some(root_body);
    crate::resolve_post::finalize(res)
}

impl Resolver {
    fn new() -> Self {
        let mut this = Self {
            funcs: Vec::new(),
            func_bodies: Vec::new(),
            strings: Vec::new(),
            str_map: FxHashMap::default(),
            global_names: Vec::new(),
            global_mutated: Vec::new(),
            global_map: FxHashMap::default(),
            num_table_sites: 0,
        };
        let _ = this.intern_str(b"Lua 5.4");
        this
    }

    pub(crate) fn intern_str(&mut self, bytes: &[u8]) -> StrId {
        if let Some(&id) = self.str_map.get(bytes) {
            return id;
        }
        let id = StrId(self.strings.len() as u32);
        let owned = bytes.to_vec();
        self.strings.push(owned.clone());
        self.str_map.insert(owned, id);
        id
    }

    fn intern_global(&mut self, name: &str) -> GlobalId {
        if let Some(&id) = self.global_map.get(name) {
            return id;
        }
        let id = GlobalId(self.global_names.len() as u32);
        self.global_names.push(name.to_owned());
        self.global_mutated.push(0);
        self.global_map.insert(name.to_owned(), id);
        id
    }

    fn alloc_func(&mut self, parent: Option<usize>, param_names: &[String]) -> usize {
        let idx = self.funcs.len();
        self.funcs.push(FuncDraft {
            parent,
            params: Vec::new(),
            num_locals: 0,
            local_reassigned: Vec::new(),
            local_captured: Vec::new(),
            upvals: Vec::new(),
            upval_names: Vec::new(),
            scopes: vec![ScopeFrame { names: Vec::new() }],
        });
        self.func_bodies.push(None);
        for p in param_names {
            let lid = self.declare_local(idx, p);
            self.funcs[idx].params.push(lid);
        }
        idx
    }

    fn declare_local(&mut self, fidx: usize, name: &str) -> LocalId {
        let f = &mut self.funcs[fidx];
        let id = LocalId(f.num_locals as u32);
        f.num_locals += 1;
        f.local_reassigned.push(0);
        f.local_captured.push(0);
        if let Some(top) = f.scopes.last_mut() {
            top.names.push((name.to_owned(), id));
        }
        id
    }

    fn find_local_in(f: &FuncDraft, name: &str) -> Option<LocalId> {
        f.scopes.iter().rev().find_map(|s| {
            s.names.iter().rev().find_map(|(n, id)| (n == name).then_some(*id))
        })
    }

    fn resolve_name(&mut self, fidx: usize, name: &str) -> NameTarget {
        if let Some(lid) = Self::find_local_in(&self.funcs[fidx], name) {
            return NameTarget::Local(lid);
        }
        if let Some(uid) = self.resolve_upval(fidx, name) {
            return NameTarget::Upval(uid);
        }
        NameTarget::Global(self.intern_global(name))
    }

    fn resolve_upval(&mut self, fidx: usize, name: &str) -> Option<UpvalId> {
        if let Some(pos) = self.funcs[fidx].upval_names.iter().position(|n| n == name) {
            return Some(UpvalId(pos as u32));
        }
        let parent = self.funcs[fidx].parent?;
        let cap = if let Some(lid) = Self::find_local_in(&self.funcs[parent], name) {
            self.funcs[parent].local_captured[lid.0 as usize] = 1;
            UpvalCapture { from_parent_upval: false, source_index: lid.0, is_box: false }
        } else {
            let p_uid = self.resolve_upval(parent, name)?;
            UpvalCapture { from_parent_upval: true, source_index: p_uid.0, is_box: false }
        };
        let uid = UpvalId(self.funcs[fidx].upvals.len() as u32);
        self.funcs[fidx].upvals.push(cap);
        self.funcs[fidx].upval_names.push(name.to_owned());
        Some(uid)
    }

    fn mark_upval_root_reassigned(&mut self, fidx: usize, uid: UpvalId) {
        let cap = self.funcs[fidx].upvals[uid.0 as usize];
        let Some(parent) = self.funcs[fidx].parent else {
            return;
        };
        if !cap.from_parent_upval {
            self.funcs[parent].local_reassigned[cap.source_index as usize] = 1;
        } else {
            self.mark_upval_root_reassigned(parent, UpvalId(cap.source_index));
        }
    }

    fn lower_block(&mut self, fidx: usize, block: &Block) -> IrBlock {
        self.funcs[fidx].scopes.push(ScopeFrame { names: Vec::new() });
        let stmts = block.stmts.iter().map(|s| self.lower_stmt(fidx, s)).collect();
        self.funcs[fidx].scopes.pop();
        IrBlock { stmts }
    }

    fn lower_stmt(&mut self, fidx: usize, stmt: &Stmt) -> IrStmt {
        match stmt {
            Stmt::Do { body } => IrStmt::Do(self.lower_block(fidx, body)),
            Stmt::Assign { targets, values, .. } => self.lower_assign(fidx, targets, values),
            Stmt::Local { names, values, .. } => self.lower_local(fidx, names, values),
            Stmt::LocalFunc { name, func } => self.lower_local_func(fidx, name, func),
            Stmt::FuncDecl { path, method, func } => {
                self.lower_func_decl(fidx, path, method.as_deref(), func)
            }
            Stmt::Call(call) => IrStmt::Call(self.lower_call(fidx, call)),
            Stmt::Return { values, .. } => {
                IrStmt::Return(values.iter().map(|e| self.lower_expr(fidx, e)).collect())
            }
            _ => self.lower_stmt_control(fidx, stmt),
        }
    }

    fn lower_stmt_control(&mut self, fidx: usize, stmt: &Stmt) -> IrStmt {
        match stmt {
            Stmt::If { branches, else_block } => self.lower_if(fidx, branches, else_block.as_ref()),
            Stmt::While { cond, body } => IrStmt::While {
                cond: self.lower_expr(fidx, cond),
                body: self.lower_block(fidx, body),
            },
            Stmt::Repeat { body, cond } => self.lower_repeat(fidx, body, cond),
            Stmt::ForNum { var, start, stop, step, body, .. } => {
                self.lower_for_num(fidx, var, start, stop, step.as_ref(), body)
            }
            Stmt::ForIn { vars, iters, body, .. } => self.lower_for_in(fidx, vars, iters, body),
            Stmt::Break(_) => IrStmt::Break,
            _ => IrStmt::Do(IrBlock { stmts: Vec::new() }),
        }
    }

    fn lower_assign(&mut self, fidx: usize, targets: &[LValue], values: &[Expr]) -> IrStmt {
        let ir_vals = values.iter().map(|e| self.lower_expr(fidx, e)).collect();
        let ir_targets = targets.iter().map(|t| self.lower_lvalue(fidx, t)).collect();
        IrStmt::Assign { targets: ir_targets, values: ir_vals }
    }

    fn lower_lvalue(&mut self, fidx: usize, lv: &LValue) -> IrLValue {
        match lv {
            LValue::Name { name, .. } => match self.resolve_name(fidx, name) {
                NameTarget::Local(lid) => {
                    self.funcs[fidx].local_reassigned[lid.0 as usize] = 1;
                    IrLValue::Local(lid)
                }
                NameTarget::Upval(uid) => {
                    self.mark_upval_root_reassigned(fidx, uid);
                    IrLValue::Upval(uid, false)
                }
                NameTarget::Global(gid) => {
                    self.global_mutated[gid.0 as usize] = 1;
                    IrLValue::Global(gid)
                }
            },
            LValue::Field { table, key, .. } => IrLValue::Field {
                table: self.lower_expr(fidx, table),
                key: self.intern_str(key.as_bytes()),
            },
            LValue::Index { table, key, .. } => {
                let tbl = self.lower_expr(fidx, table);
                match self.lower_expr(fidx, key) {
                    IrExpr::Str(sid) => IrLValue::Field { table: tbl, key: sid },
                    other => IrLValue::Index { table: tbl, key: Box::new(other) },
                }
            }
        }
    }

    fn lower_local(&mut self, fidx: usize, names: &[(String, quench_lua::ast::LocalAttr)], values: &[Expr]) -> IrStmt {
        let ir_vals = values.iter().map(|e| self.lower_expr(fidx, e)).collect();
        let locals = names.iter().map(|(n, _)| self.declare_local(fidx, n)).collect();
        IrStmt::Local { locals, values: ir_vals }
    }

    fn lower_local_func(&mut self, fidx: usize, name: &str, func: &FuncBody) -> IrStmt {
        let lid = self.declare_local(fidx, name);
        let fid = self.lower_func_expr(fidx, &func.params, func);
        IrStmt::Local { locals: vec![lid], values: vec![IrExpr::Closure(fid)] }
    }

    fn lower_func_decl(&mut self, fidx: usize, path: &[String], method: Option<&str>, func: &FuncBody) -> IrStmt {
        let mut params = Vec::with_capacity(func.params.len() + 1);
        if method.is_some() {
            params.push("self".to_owned());
        }
        params.extend(func.params.iter().cloned());
        let fid = self.lower_func_expr(fidx, &params, func);
        let target = self.lower_decl_path(fidx, path, method);
        IrStmt::Assign { targets: vec![target], values: vec![IrExpr::Closure(fid)] }
    }

    fn lower_decl_path(&mut self, fidx: usize, path: &[String], method: Option<&str>) -> IrLValue {
        let Some((first, rest)) = path.split_first() else {
            unreachable!("parser ensures non-empty function path");
        };
        if rest.is_empty() && method.is_none() {
            return self.lower_lvalue(fidx, &LValue::Name { name: first.clone(), span: Default::default() });
        }
        let mut base = self.lower_expr(fidx, &Expr::Name(first.clone(), Default::default()));
        let split_at = if method.is_some() { rest.len() } else { rest.len() - 1 };
        for seg in &rest[..split_at] {
            let key = self.intern_str(seg.as_bytes());
            base = IrExpr::Field { table: Box::new(base), key };
        }
        let field = method.unwrap_or_else(|| &rest[split_at]);
        IrLValue::Field { table: base, key: self.intern_str(field.as_bytes()) }
    }

    fn lower_func_expr(&mut self, parent: usize, params: &[String], func: &FuncBody) -> FuncId {
        let child = self.alloc_func(Some(parent), params);
        let body = self.lower_block(child, &func.body);
        self.func_bodies[child] = Some(body);
        FuncId(child as u32)
    }

    fn lower_if(&mut self, fidx: usize, branches: &[(Expr, Block)], else_block: Option<&Block>) -> IrStmt {
        let ir_branches = branches
            .iter()
            .map(|(c, b)| (self.lower_expr(fidx, c), self.lower_block(fidx, b)))
            .collect();
        let ir_else = else_block.map(|b| self.lower_block(fidx, b));
        IrStmt::If { branches: ir_branches, else_block: ir_else }
    }

    fn lower_repeat(&mut self, fidx: usize, body: &Block, cond: &Expr) -> IrStmt {
        self.funcs[fidx].scopes.push(ScopeFrame { names: Vec::new() });
        let stmts = body.stmts.iter().map(|s| self.lower_stmt(fidx, s)).collect();
        let cond_ir = self.lower_expr(fidx, cond);
        self.funcs[fidx].scopes.pop();
        IrStmt::Repeat { body: IrBlock { stmts }, cond: cond_ir }
    }

    fn lower_for_num(&mut self, fidx: usize, var: &str, start: &Expr, stop: &Expr, step: Option<&Expr>, body: &Block) -> IrStmt {
        let ir_start = self.lower_expr(fidx, start);
        let ir_stop = self.lower_expr(fidx, stop);
        let ir_step = step.map(|s| self.lower_expr(fidx, s));
        self.funcs[fidx].scopes.push(ScopeFrame { names: Vec::new() });
        let lid = self.declare_local(fidx, var);
        let ir_body = self.lower_block(fidx, body);
        self.funcs[fidx].scopes.pop();
        IrStmt::ForNum { var: lid, start: ir_start, stop: ir_stop, step: ir_step, body: ir_body }
    }

    fn lower_for_in(&mut self, fidx: usize, vars: &[String], iters: &[Expr], body: &Block) -> IrStmt {
        let ir_iters = iters.iter().map(|e| self.lower_expr(fidx, e)).collect();
        self.funcs[fidx].scopes.push(ScopeFrame { names: Vec::new() });
        let ir_vars = vars.iter().map(|v| self.declare_local(fidx, v)).collect();
        let ir_body = self.lower_block(fidx, body);
        self.funcs[fidx].scopes.pop();
        IrStmt::ForIn { vars: ir_vars, iters: ir_iters, body: ir_body }
    }

    fn lower_call(&mut self, fidx: usize, call: &CallExpr) -> IrCall {
        IrCall {
            id: 0,
            callee: Box::new(self.lower_expr(fidx, &call.callee)),
            method: call.method.as_ref().map(|m| self.intern_str(m.as_bytes())),
            args: call.args.iter().map(|e| self.lower_expr(fidx, e)).collect(),
        }
    }

    fn lower_expr(&mut self, fidx: usize, expr: &Expr) -> IrExpr {
        match expr {
            Expr::Nil(_) => IrExpr::Nil,
            Expr::Bool(b, _) => IrExpr::Bool(*b),
            Expr::Int(i, _) => IrExpr::Int(*i),
            Expr::Float(f, _) => IrExpr::Float(*f),
            Expr::Str(bytes, _) => IrExpr::Str(self.intern_str(bytes)),
            Expr::Paren(inner, _) => self.lower_expr(fidx, inner),
            Expr::Name(name, _) => match self.resolve_name(fidx, name) {
                NameTarget::Local(lid) => IrExpr::Local(lid),
                NameTarget::Upval(uid) => IrExpr::Upval(uid, false),
                NameTarget::Global(gid) => IrExpr::Global(gid),
            },
            _ => self.lower_expr_compound(fidx, expr),
        }
    }

    fn lower_expr_compound(&mut self, fidx: usize, expr: &Expr) -> IrExpr {
        match expr {
            Expr::Unary { op, expr: inner, .. } => self.lower_unary(fidx, *op, inner),
            Expr::Binary { op, left, right, .. } => IrExpr::Binary {
                op: *op,
                left: Box::new(self.lower_expr(fidx, left)),
                right: Box::new(self.lower_expr(fidx, right)),
            },
            Expr::Table { fields, .. } => self.lower_table(fidx, fields),
            Expr::Function(fb) => IrExpr::Closure(self.lower_func_expr(fidx, &fb.params, fb)),
            Expr::Call(call) => IrExpr::Call(self.lower_call(fidx, call)),
            Expr::Field { table, key, .. } => IrExpr::Field {
                table: Box::new(self.lower_expr(fidx, table)),
                key: self.intern_str(key.as_bytes()),
            },
            Expr::Index { table, key, .. } => {
                let tbl = Box::new(self.lower_expr(fidx, table));
                match self.lower_expr(fidx, key) {
                    IrExpr::Str(sid) => IrExpr::Field { table: tbl, key: sid },
                    other => IrExpr::Index { table: tbl, key: Box::new(other) },
                }
            }
            _ => IrExpr::Nil,
        }
    }

    fn lower_unary(&mut self, fidx: usize, op: UnOp, inner: &Expr) -> IrExpr {
        if op == UnOp::Neg
            && let Expr::Int(n, _) = inner
        {
            return IrExpr::Int(-*n);
        }
        IrExpr::Unary { op, expr: Box::new(self.lower_expr(fidx, inner)) }
    }

    fn lower_table(&mut self, fidx: usize, fields: &[TableField]) -> IrExpr {
        let site = TableSiteId(self.num_table_sites as u32);
        self.num_table_sites += 1;
        let ir_fields = fields
            .iter()
            .map(|f| match f {
                TableField::Positional(e) => IrTableField::Positional(self.lower_expr(fidx, e)),
                TableField::Named(k, e) => IrTableField::Named(self.intern_str(k.as_bytes()), self.lower_expr(fidx, e)),
                TableField::Indexed(k, v) => {
                    let kv = self.lower_expr(fidx, k);
                    let vv = self.lower_expr(fidx, v);
                    match kv {
                        IrExpr::Str(sid) => IrTableField::Named(sid, vv),
                        other => IrTableField::Indexed(other, vv),
                    }
                }
            })
            .collect();
        IrExpr::Table { site, fields: ir_fields }
    }
}

enum NameTarget {
    Local(LocalId),
    Upval(UpvalId),
    Global(GlobalId),
}
