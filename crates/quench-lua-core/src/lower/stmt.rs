//! Blocks and statements. A `local` statement nests the rest of its block inside a DSL `let`
//! (or a cell binding), so the scope of a local is exactly the rest of its block.

use quench_core::term::T;
use quench_lua_syntax::ast::{Block, Expr, FuncBody, LValue, LocalAttr, Span, Stmt};

use super::{Local, Lowered, Lowerer, Tail};

/// Where an assignment stores: a local cell, a global, or a field of an evaluated table.
pub(crate) enum Place {
    Local(Local),
    Global(String),
    Index(T, T),
}

impl Lowerer<'_> {
    /// A block in its own scope.
    pub(crate) fn block(&mut self, stmts: &[Stmt], tail: Tail<'_>) -> Lowered<T> {
        let mark = self.scope_mark();
        let out = self.seq(stmts, tail);
        self.scope_truncate(mark);
        out
    }

    fn seq(&mut self, stmts: &[Stmt], tail: Tail<'_>) -> Lowered<T> {
        let mut parts = Vec::with_capacity(stmts.len() + 1);
        for (i, stmt) in stmts.iter().enumerate() {
            let rest = &stmts[i + 1..];
            match stmt {
                Stmt::Local { names, values, span } => {
                    parts.push(self.local_stmt(names, values, *span, rest, tail)?);
                    return Ok(self.sequence(parts));
                }
                Stmt::LocalFunc { name, func } => {
                    parts.push(self.local_func(name, func, rest, tail)?);
                    return Ok(self.sequence(parts));
                }
                other => parts.push(self.stmt(other)?),
            }
        }
        parts.push(self.tail(tail)?);
        Ok(self.sequence(parts))
    }

    fn sequence(&mut self, mut parts: Vec<T>) -> T {
        if parts.len() == 1 { parts.remove(0) } else { self.app("do", &parts) }
    }

    fn tail(&mut self, tail: Tail<'_>) -> Lowered<T> {
        match tail {
            Tail::Nil => Ok(self.nil()),
            Tail::Until(cond, lp) => {
                let test = self.expr(cond)?;
                let again = self.list(&[lp, lp]);
                let done = self.loop_done();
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
        let mut locals = Vec::with_capacity(names.len());
        for (name, _) in names {
            let cell = self.is_assigned(name);
            locals.push(self.declare(name, cell));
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

    pub(crate) fn stmt(&mut self, stmt: &Stmt) -> Lowered<T> {
        match stmt {
            Stmt::Do { body } => self.block(&body.stmts, Tail::Nil),
            Stmt::Assign { targets, values, .. } => self.assign(targets, values),
            Stmt::Call(call) => self.call(call),
            Stmt::FuncDecl { path, method, func } => self.func_decl(path, method.as_deref(), func),
            Stmt::Break(span) => self.break_stmt(*span),
            Stmt::Return { values, .. } => {
                let results = self.explist(values)?;
                let k = self.escape_k();
                Ok(self.app("shift", &[k, results]))
            }
            Stmt::Label { span, .. } => self.err(*span, "labels are not supported"),
            Stmt::Goto { span, .. } => self.err(*span, "goto is not supported"),
            Stmt::Local { .. } | Stmt::LocalFunc { .. } => {
                self.err(Span::default(), "internal: local statement outside a block")
            }
            control => self.control_stmt(control),
        }
    }

    /// `break`: escapes to the innermost loop's reset with its exit marker.
    fn break_stmt(&mut self, span: Span) -> Lowered<T> {
        if self.loop_depth() == 0 {
            return self.err(span, "break outside a loop");
        }
        let k = self.escape_k();
        let done = self.loop_done();
        Ok(self.app("shift", &[k, done]))
    }

    fn control_stmt(&mut self, stmt: &Stmt) -> Lowered<T> {
        match stmt {
            Stmt::If { branches, else_block } => self.if_stmt(branches, else_block.as_ref()),
            Stmt::While { cond, body } => self.while_loop(cond, body),
            Stmt::Repeat { body, cond } => self.repeat_loop(body, cond),
            Stmt::ForNum { var, start, stop, step, body, .. } => {
                self.for_num(var, start, stop, step.as_ref(), body)
            }
            Stmt::ForIn { vars, iters, body, .. } => self.for_in(vars, iters, body),
            _ => self.err(Span::default(), "internal: not a control statement"),
        }
    }

    fn if_stmt(&mut self, branches: &[(Expr, Block)], else_block: Option<&Block>) -> Lowered<T> {
        let mut acc = match else_block {
            Some(block) => self.block(&block.stmts, Tail::Nil)?,
            None => self.nil(),
        };
        for (cond, body) in branches.iter().rev() {
            let test = self.expr(cond)?;
            let then = self.block(&body.stmts, Tail::Nil)?;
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

    /// Where a bare name is stored: its local cell, or the global.
    pub(crate) fn name_place(&self, name: &str) -> Place {
        match self.lookup(name) {
            Some(local) => Place::Local(local),
            None => Place::Global(name.to_owned()),
        }
    }

    pub(crate) fn store_place(&mut self, place: &Place, value: T) -> Lowered<T> {
        match place {
            Place::Local(local) => self.write_local(local, value),
            Place::Global(name) => {
                let globals = self.atom("lua-globals");
                let key = self.bytes(name.as_bytes());
                Ok(self.app("lua-setindex", &[globals, key, value]))
            }
            Place::Index(obj, key) => Ok(self.app("lua-setindex", &[*obj, *key, value])),
        }
    }

    /// Multiple assignment: table and key expressions, then all values, then the stores.
    fn assign(&mut self, targets: &[LValue], values: &[Expr]) -> Lowered<T> {
        let mut pre = Vec::new();
        let places = self.assign_places(targets, &mut pre)?;
        let (list_bind, inits) = self.value_inits(targets.len(), values)?;
        let mut value_binds = Vec::with_capacity(inits.len());
        let mut sets = Vec::with_capacity(places.len());
        for (place, init) in places.iter().zip(inits) {
            let tmp = self.fresh("val");
            value_binds.push((tmp, init));
            sets.push(self.store_place(place, tmp)?);
        }
        let mut term = self.sequence(sets);
        for (tmp, init) in value_binds.into_iter().rev() {
            term = self.let1(tmp, init, term);
        }
        if let Some((tmp, list)) = list_bind {
            term = self.let1(tmp, list, term);
        }
        for (tmp, init) in pre.into_iter().rev() {
            term = self.let1(tmp, init, term);
        }
        Ok(term)
    }

    /// The stores of an assignment's targets. A table or key expression is evaluated once,
    /// into a temporary recorded in `pre`.
    fn assign_places(&mut self, targets: &[LValue], pre: &mut Vec<(T, T)>) -> Lowered<Vec<Place>> {
        let mut places = Vec::with_capacity(targets.len());
        for target in targets {
            let place = match target {
                LValue::Name { name, .. } => self.name_place(name),
                LValue::Field { table, key, .. } => {
                    let obj = self.expr(table)?;
                    let tmp = self.fresh("obj");
                    pre.push((tmp, obj));
                    Place::Index(tmp, self.bytes(key.as_bytes()))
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
