//! Calls, multiple results and table constructors.

use quench_core::term::T;
use quench_lua_syntax::ast::{CallExpr, Expr, TableField};
use quench_lua_syntax::parse_chunk;

use super::{LowerError, Lowered, Lowerer, analysis};

/// The most arguments a call passes positionally: `lua-callN` takes N up to this, `lua-methodN`
/// takes N up to one less (the object is its first argument). More, or a multi-value tail, go
/// through `lua-apply` / `lua-method-apply` with the list of all arguments.
pub(crate) const MAX_CALL_ARGS: usize = 4;
pub(crate) const MAX_METHOD_ARGS: usize = MAX_CALL_ARGS - 1;

impl Lowerer<'_> {
    /// A call as the list of its results: `(lua-callN f a ...)` or `(lua-methodN cells site o name a
    /// ...)`, or `(lua-apply f args)` and `(lua-method-apply cells site o name args)` for a list of
    /// arguments. A method call's cells and site number name its entry in the method cache.
    pub(crate) fn call(&mut self, c: &CallExpr) -> Lowered<T> {
        if let Some(src) = self.literal_load(c) {
            return self.load_literal(src);
        }
        match &c.method {
            Some(name) => {
                let o = self.expr(&c.callee)?;
                let key = self.bytes(name.as_bytes());
                let (cells, site) = self.call_site();
                if let Some(mut args) = self.positional(&c.args, MAX_METHOD_ARGS)? {
                    args.splice(0..0, [cells, site, o, key]);
                    return Ok(self.app(&format!("lua-method{}", c.args.len()), &args));
                }
                let args = self.explist(&c.args)?;
                Ok(self.app("lua-method-apply", &[cells, site, o, key, args]))
            }
            None => {
                let f = self.expr(&c.callee)?;
                if let Some(mut args) = self.positional(&c.args, MAX_CALL_ARGS)? {
                    args.insert(0, f);
                    return Ok(self.app(&format!("lua-call{}", c.args.len()), &args));
                }
                let args = self.explist(&c.args)?;
                Ok(self.app("lua-apply", &[f, args]))
            }
        }
    }

    /// The expressions of a call as separate terms, when they are few and the last is not a
    /// multi-value expression (a call or `...`, which expands to a list of values).
    fn positional(&mut self, exprs: &[Expr], limit: usize) -> Lowered<Option<Vec<T>>> {
        let fixed = exprs.last().is_none_or(|last| !last.is_multival());
        if exprs.len() > limit || !fixed {
            return Ok(None);
        }
        let mut terms = Vec::with_capacity(exprs.len());
        for e in exprs {
            terms.push(self.expr(e)?);
        }
        Ok(Some(terms))
    }

    /// The list of all values of an expression list: the last expression expands to all its
    /// values when it is a call or `...`.
    pub(crate) fn explist(&mut self, exprs: &[Expr]) -> Lowered<T> {
        let Some((last, init)) = exprs.split_last() else {
            return Ok(self.nil());
        };
        let mut singles = Vec::with_capacity(exprs.len());
        for e in init {
            singles.push(self.expr(e)?);
        }
        if !last.is_multival() {
            singles.push(self.expr(last)?);
            return Ok(self.runtime_list(&singles));
        }
        let tail = self.multi(last)?;
        if singles.is_empty() {
            return Ok(tail);
        }
        let head = self.runtime_list(&singles);
        Ok(self.app("concat", &[head, tail]))
    }

    /// `load "<literal>"` is compiled now: the chunk becomes a function value. Any other
    /// `load` is an ordinary global, which this core does not define.
    fn literal_load<'a>(&self, c: &'a CallExpr) -> Option<&'a [u8]> {
        if c.method.is_some() {
            return None;
        }
        let Expr::Name(name, _) = c.callee.as_ref() else { return None };
        match (name.as_str(), c.args.as_slice()) {
            ("load", [Expr::Str(src, _)]) if self.lookup(name).is_none() => Some(src),
            _ => None,
        }
    }

    fn load_literal(&mut self, src: &[u8]) -> Lowered<T> {
        let chunk = parse_chunk(src).map_err(|e| LowerError {
            line: e.span.line,
            message: format!("load: {e}"),
        })?;
        self.assigned.extend(analysis::assigned_names(&chunk));
        let closure = self.function(&[], true, &chunk)?;
        Ok(self.runtime_list(&[closure]))
    }

    /// A table constructor: fields are stored in source order into a fresh table, which is sized
    /// up front for its counted fields (`lua-new-table-sized`): the positional items (less a
    /// multi-value tail, whose length is dynamic) and the others.
    pub(crate) fn table(&mut self, fields: &[TableField]) -> Lowered<T> {
        let t = self.fresh("tbl");
        let positional_total = fields.iter().filter(|f| matches!(f, TableField::Positional(_))).count();
        let tail_multi = matches!(fields.last(), Some(TableField::Positional(e)) if e.is_multival());
        let na = positional_total - usize::from(tail_multi);
        let nh = fields.len() - positional_total;
        let sizes = [self.int(na as i64), self.int(nh as i64)];
        let mut sets = Vec::with_capacity(fields.len() + 1);
        let mut positional = 0_i64;
        for (i, field) in fields.iter().enumerate() {
            let last = i + 1 == fields.len();
            sets.push(self.table_store(t, field, last, &mut positional)?);
        }
        sets.push(t);
        let body = self.app("do", &sets);
        let new_table = self.app("lua-new-table-sized", &sizes);
        Ok(self.let1(t, new_table, body))
    }

    /// One constructor field as a store into the table `t`; `positional` counts the
    /// array items written so far.
    fn table_store(&mut self, t: T, field: &TableField, last: bool, positional: &mut i64) -> Lowered<T> {
        match field {
            TableField::Positional(e) if last && e.is_multival() => {
                let start = self.int(*positional + 1);
                let values = self.multi(e)?;
                Ok(self.app("lua-setlist", &[t, start, values]))
            }
            TableField::Positional(e) => {
                *positional += 1;
                let key = self.int(*positional);
                let value = self.expr(e)?;
                Ok(self.app("lua-rawset", &[t, key, value]))
            }
            TableField::Named(name, e) => {
                let key = self.bytes(name.as_bytes());
                let value = self.expr(e)?;
                Ok(self.app("lua-init-field", &[t, key, value]))
            }
            TableField::Indexed(k, e) => {
                let key = self.expr(k)?;
                let value = self.expr(e)?;
                Ok(self.app("lua-rawset", &[t, key, value]))
            }
        }
    }
}
