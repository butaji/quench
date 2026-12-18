//! Blocks and statements. A `local` statement nests the rest of its block inside a DSL `let`
//! (or a cell binding), so the scope of a local is exactly the rest of its block. An assignment
//! to a plain local rebinds it the same way (see `rebind`).

use quench_core::term::T;
use quench_lua_syntax::ast::{Block, Expr, FuncBody, LValue, LocalAttr, Span, Stmt};

use super::types::Ty;
use super::{Local, Lowered, Lowerer, Tail};

/// Where an assignment stores: a local cell, a plain local (rebound), a global, or a field of
/// an evaluated table.
pub(crate) enum Place {
    Local(Local),
    Promoted(String),
    Global(String),
    Index(T, T),
    /// `obj.name = v` for a constant name: the field site `(cells, site)`.
    Field { obj: T, key: T, cells: T, site: T },
}

impl Lowerer<'_> {
    /// A block in its own scope.
    pub(crate) fn block(&mut self, stmts: &[Stmt], tail: Tail<'_>) -> Lowered<T> {
        let mark = self.scope_mark();
        let out = self.seq(stmts, tail);
        self.scope_truncate(mark);
        out
    }

    /// The statements of a block, then its tail. A statement that binds names (a `local`, or
    /// an assignment to a plain local) nests the rest of the block inside its bindings.
    pub(crate) fn seq(&mut self, stmts: &[Stmt], tail: Tail<'_>) -> Lowered<T> {
        let mut parts = Vec::with_capacity(stmts.len() + 1);
        for (i, stmt) in stmts.iter().enumerate() {
            let rest = &stmts[i + 1..];
            if let Some(term) = self.result_stmt(stmt, rest, tail)? {
                parts.push(term);
                return Ok(self.sequence(parts));
            }
            match stmt {
                Stmt::Local { names, values, span } => {
                    parts.push(self.local_stmt(names, values, *span, rest, tail)?);
                    return Ok(self.sequence(parts));
                }
                Stmt::LocalFunc { name, func } => {
                    parts.push(self.local_func(name, func, rest, tail)?);
                    return Ok(self.sequence(parts));
                }
                other => {
                    if let Some(term) = self.rebinding(other, rest, tail)? {
                        parts.push(term);
                        return Ok(self.sequence(parts));
                    }
                    parts.push(self.stmt(other)?);
                }
            }
        }
        parts.push(self.tail(tail)?);
        Ok(self.sequence(parts))
    }

    pub(crate) fn sequence(&mut self, mut parts: Vec<T>) -> T {
        if parts.len() == 1 { parts.remove(0) } else { self.app("do", &parts) }
    }

    fn tail(&mut self, tail: Tail<'_>) -> Lowered<T> {
        match tail {
            Tail::Nil | Tail::Result => Ok(self.nil()),
            Tail::Yield(names) => Ok(self.state_list(names)),
            Tail::Recur(lp, names) => Ok(self.again(lp, names)),
            Tail::Until(cond, lp, names) => {
                let test = self.expr(cond)?;
                let done = self.done_state(names);
                let again = self.again(lp, names);
                Ok(self.app("if", &[test, done, again]))
            }
        }
    }

    /// `local a, b = values` around the rest of the block.
    fn local_stmt(
        &mut self,
        names: &[(String, LocalAttr)],
        values: &[Expr],
        span: Span,
        rest: &[Stmt],
        tail: Tail<'_>,
    ) -> Lowered<T> {
        if names.iter().any(|(_, attr)| *attr == LocalAttr::Close) {
            return self.err(span, "<close> variables are not supported");
        }
        let (pre, inits) = self.value_inits(names.len(), values)?;
        let tys: Vec<Ty> = (0..names.len()).map(|i| values.get(i).map_or(Ty::Unknown, |e| self.type_of(e))).collect();
        let mut locals = Vec::with_capacity(names.len());
        for ((name, _), ty) in names.iter().zip(tys) {
            let cell = self.needs_cell(name);
            locals.push(self.declare_typed(name, cell, ty));
        }
        let mut term = self.seq(rest, tail)?;
        for (local, init) in locals.into_iter().zip(inits).rev() {
            term = self.bind(&local, init, term);
        }
        if let Some((tmp, list)) = pre {
            term = self.let1(tmp, list, term);
        }
        Ok(term)
    }

    /// `local function f`: the name is in scope in its own body, so it is always a cell.
    fn local_func(&mut self, name: &str, func: &FuncBody, rest: &[Stmt], tail: Tail<'_>) -> Lowered<T> {
        let local = self.declare(name, true);
        let closure = self.function(&func.params, func.variadic, &func.body)?;
        let body = self.seq(rest, tail)?;
        Ok(self.bind(&local, closure, body))
    }

    /// The initial values of `n` names from an expression list: one term per name, plus the
    /// binding of the whole list when some name takes a value from a multi-valued tail.
    pub(crate) fn value_inits(&mut self, n: usize, values: &[Expr]) -> Lowered<(Option<(T, T)>, Vec<T>)> {
        if values.len() == n {
            let mut out = Vec::with_capacity(n);
            for v in values {
                out.push(self.expr(v)?);
            }
            return Ok((None, out));
        }
        let list = self.explist(values)?;
        let tmp = self.fresh("vals");
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let index = self.int(i64::try_from(i).unwrap_or(i64::MAX));
            out.push(self.app("lua-arg", &[tmp, index]));
        }
        Ok((Some((tmp, list)), out))
    }

    /// A statement whose value is discarded. Assignments and the statements that bind names
    /// are lowered by `rebinding`, which also nests the rest of the block.
    pub(crate) fn stmt(&mut self, stmt: &Stmt) -> Lowered<T> {
        match stmt {
            Stmt::Do { .. }
            | Stmt::If { .. }
            | Stmt::While { .. }
            | Stmt::Repeat { .. }
            | Stmt::ForNum { .. }
            | Stmt::ForIn { .. } => self.control(stmt, &[]),
            Stmt::Assign { targets, values, .. } => self.assign_rest(targets, values, &[], Tail::Nil),
            Stmt::Call(call) => self.call(call),
            Stmt::FuncDecl { path, method, func } => self.func_decl(path, method.as_deref(), func),
            Stmt::Break(span) => self.break_stmt(*span),
            Stmt::Return { values, .. } => {
                let results = self.explist(values)?;
                self.mark_escape();
                let k = self.escape_k();
                Ok(self.app("shift", &[k, results]))
            }
            Stmt::Label { span, .. } => self.err(*span, "labels are not supported"),
            Stmt::Goto { span, .. } => self.err(*span, "goto is not supported"),
            Stmt::Local { .. } | Stmt::LocalFunc { .. } => {
                self.err(Span::default(), "internal: local statement outside a block")
            }
        }
    }

    /// A statement at the end of a function body (`Tail::Result`): a `return` is the body's value,
    /// and an `if` with at most one falling branch takes the statements after it.
    fn result_stmt(&mut self, stmt: &Stmt, rest: &[Stmt], tail: Tail<'_>) -> Lowered<Option<T>> {
        if !is_result(tail) {
            return Ok(None);
        }
        match stmt {
            Stmt::Return { values, .. } => self.explist(values).map(Some),
            Stmt::If { branches, else_block } if single_fallthrough(branches, else_block.as_ref()) => {
                self.if_result(branches, else_block.as_ref(), rest).map(Some)
            }
            _ => Ok(None),
        }
    }

    /// The statements after an `if` in a function body, when at most one of its branches falls
    /// through to them. Such a `if` takes them into that branch: `if c then return e end; S`
    /// becomes `(if c e S')`, so the rest is placed once and no code is duplicated.
    fn if_result(&mut self, branches: &[(Expr, Block)], else_block: Option<&Block>, rest: &[Stmt]) -> Lowered<T> {
        let mut acc = match else_block {
            Some(block) => self.branch(&block.stmts, rest)?,
            None => self.branch(&[], rest)?,
        };
        for (cond, body) in branches.iter().rev() {
            let test = self.expr(cond)?;
            let then = self.branch(&body.stmts, rest)?;
            acc = self.app("if", &[test, then, acc]);
        }
        Ok(acc)
    }

    /// A branch of `if_result`: its statements, then `rest` when the branch falls through.
    fn branch(&mut self, stmts: &[Stmt], rest: &[Stmt]) -> Lowered<T> {
        if rest.is_empty() || !falls_through(stmts) {
            return self.block(stmts, Tail::Result);
        }
        let joined: Vec<Stmt> = stmts.iter().chain(rest).cloned().collect();
        self.block(&joined, Tail::Result)
    }

    /// `break`: escapes to the innermost loop's reset with that loop's state at this point.
    fn break_stmt(&mut self, span: Span) -> Lowered<T> {
        let Some(lp) = self.loops.last_mut() else {
            return self.err(span, "break outside a loop");
        };
        lp.breaks = true;
        let names = lp.names.clone();
        let k = self.escape_k();
        let done = self.done_state(&names);
        Ok(self.app("shift", &[k, done]))
    }

    /// A compound statement. Its value is the state of `names` (the outer locals it assigns)
    /// when it completes; a loop's value is its `(done . state)` result.
    pub(crate) fn control(&mut self, stmt: &Stmt, names: &[String]) -> Lowered<T> {
        match stmt {
            Stmt::Do { body } => self.block(&body.stmts, Tail::Yield(names)),
            Stmt::If { branches, else_block } => self.if_stmt(branches, else_block.as_ref(), names),
            Stmt::While { cond, body } => self.while_loop(cond, body, names),
            Stmt::Repeat { body, cond } => self.repeat_loop(body, cond, names),
            Stmt::ForNum { var, start, stop, step, body, .. } => {
                self.for_num(var, start, stop, step.as_ref(), body, names)
            }
            Stmt::ForIn { vars, iters, body, .. } => self.for_in(vars, iters, body, names),
            _ => self.err(Span::default(), "internal: not a compound statement"),
        }
    }

    fn if_stmt(&mut self, branches: &[(Expr, Block)], else_block: Option<&Block>, names: &[String]) -> Lowered<T> {
        let mut acc = match else_block {
            Some(block) => self.block(&block.stmts, Tail::Yield(names))?,
            None => self.state_list(names),
        };
        for (cond, body) in branches.iter().rev() {
            let test = self.expr(cond)?;
            let then = self.block(&body.stmts, Tail::Yield(names))?;
            acc = self.app("if", &[test, then, acc]);
        }
        Ok(acc)
    }

    /// `function a.b:c(...)`: a method gets `self` as its first parameter.
    fn func_decl(&mut self, path: &[String], method: Option<&str>, func: &FuncBody) -> Lowered<T> {
        let mut params = Vec::with_capacity(func.params.len() + 1);
        if method.is_some() {
            params.push("self".to_owned());
        }
        params.extend(func.params.iter().cloned());
        let closure = self.function(&params, func.variadic, &func.body)?;
        let mut keys: Vec<&str> = path.iter().map(String::as_str).collect();
        keys.extend(method);
        let Some((last, middle)) = keys.split_last() else {
            return self.err(func.span, "internal: empty function name");
        };
        let place = match middle.split_first() {
            None => self.name_place(last),
            Some((first, more)) => {
                let mut obj = self.name_ref(first);
                for key in more {
                    let k = self.bytes(key.as_bytes());
                    obj = self.app("lua-index", &[obj, k]);
                }
                let k = self.bytes(last.as_bytes());
                Place::Index(obj, k)
            }
        };
        self.store_place(&place, closure)
    }

    /// Where a bare name is stored: its local cell, its plain local, or the global.
    pub(crate) fn name_place(&self, name: &str) -> Place {
        match self.lookup(name) {
            Some(local) if local.cell => Place::Local(local),
            Some(_) => Place::Promoted(name.to_owned()),
            None => Place::Global(name.to_owned()),
        }
    }

    pub(crate) fn store_place(&mut self, place: &Place, value: T) -> Lowered<T> {
        match place {
            Place::Local(local) => self.write_local(local, value),
            Place::Promoted(_) => Err(super::LowerError {
                line: 0,
                message: "internal: a plain local is rebound, not stored".into(),
            }),
            Place::Global(name) => {
                let globals = self.atom("lua-globals");
                let key = self.bytes(name.as_bytes());
                Ok(self.app("lua-setindex", &[globals, key, value]))
            }
            Place::Index(obj, key) => Ok(self.app("lua-setindex", &[*obj, *key, value])),
            Place::Field { obj, key, cells, site } => {
                Ok(self.app("lua-setindex-site", &[*cells, *site, *obj, *key, value]))
            }
        }
    }

    /// The stores of an assignment's targets. A table or key expression is evaluated once,
    /// into a temporary recorded in `pre`.
    pub(crate) fn assign_places(&mut self, targets: &[LValue], pre: &mut Vec<(T, T)>) -> Lowered<Vec<Place>> {
        let mut places = Vec::with_capacity(targets.len());
        for target in targets {
            let place = match target {
                LValue::Name { name, .. } => self.name_place(name),
                LValue::Field { table, key, .. } => {
                    let obj = self.expr(table)?;
                    let tmp = self.fresh("obj");
                    pre.push((tmp, obj));
                    let k = self.bytes(key.as_bytes());
                    let (cells, site) = self.call_site();
                    Place::Field { obj: tmp, key: k, cells, site }
                }
                LValue::Index { table, key, .. } => {
                    let obj = self.expr(table)?;
                    let tmp_obj = self.fresh("obj");
                    pre.push((tmp_obj, obj));
                    let k = self.expr(key)?;
                    let tmp_key = self.fresh("key");
                    pre.push((tmp_key, k));
                    Place::Index(tmp_obj, tmp_key)
                }
            };
            places.push(place);
        }
        Ok(places)
    }
}

fn is_result(tail: Tail<'_>) -> bool {
    matches!(tail, Tail::Result)
}

/// Whether a block can fall through to the statement after it: its last statement is not a
/// `return`, nor an `if` whose branches all return.
fn falls_through(stmts: &[Stmt]) -> bool {
    match stmts.last() {
        Some(Stmt::Return { .. }) => false,
        Some(Stmt::If { branches, else_block: Some(otherwise) }) => {
            branches.iter().any(|(_, b)| falls_through(&b.stmts)) || falls_through(&otherwise.stmts)
        }
        _ => true,
    }
}

/// Whether at most one branch of an `if` falls through (a missing `else` falls through).
fn single_fallthrough(branches: &[(Expr, Block)], else_block: Option<&Block>) -> bool {
    let then_falls = branches.iter().filter(|(_, b)| falls_through(&b.stmts)).count();
    let else_falls = usize::from(else_block.is_none_or(|b| falls_through(&b.stmts)));
    then_falls + else_falls <= 1
}
