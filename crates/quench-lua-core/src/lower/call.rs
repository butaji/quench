//! Calls, multiple results and table constructors.

use quench_core::term::T;
use quench_lua_syntax::ast::{CallExpr, Expr, TableField};
use quench_lua_syntax::parse_chunk;

use super::{LowerError, Lowered, Lowerer, analysis};

impl Lowerer<'_> {
    /// A call as the list of its results: `(lua-call f args)` or `(lua-method o name args)`.
    pub(crate) fn call(&mut self, c: &CallExpr) -> Lowered<T> {
        if let Some(src) = self.literal_load(c) {
            return self.load_literal(src);
        }
        match &c.method {
            Some(name) => {
                let o = self.expr(&c.callee)?;
                let key = self.bytes(name.as_bytes());
                let args = self.explist(&c.args)?;
                Ok(self.app("lua-method", &[o, key, args]))
            }
            None => {
                let f = self.expr(&c.callee)?;
                let args = self.explist(&c.args)?;
                Ok(self.app("lua-call", &[f, args]))
            }
        }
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

    /// A table constructor: fields are stored in source order into a fresh table.
    pub(crate) fn table(&mut self, fields: &[TableField]) -> Lowered<T> {
        let t = self.fresh("tbl");
        let mut sets = Vec::with_capacity(fields.len() + 1);
        let mut positional = 0_i64;
        for (i, field) in fields.iter().enumerate() {
            let last = i + 1 == fields.len();
            match field {
                TableField::Positional(e) if last && e.is_multival() => {
                    let start = self.int(positional + 1);
                    let values = self.multi(e)?;
                    sets.push(self.app("lua-setlist", &[t, start, values]));
                }
                TableField::Positional(e) => {
                    positional += 1;
                    let key = self.int(positional);
                    let value = self.expr(e)?;
                    sets.push(self.app("lua-rawset", &[t, key, value]));
                }
                TableField::Named(name, e) => {
                    let key = self.bytes(name.as_bytes());
                    let value = self.expr(e)?;
                    sets.push(self.app("lua-rawset", &[t, key, value]));
                }
                TableField::Indexed(k, e) => {
                    let key = self.expr(k)?;
                    let value = self.expr(e)?;
                    sets.push(self.app("lua-rawset", &[t, key, value]));
                }
            }
        }
        sets.push(t);
        let body = self.app("do", &sets);
        let new_table = self.app("lua-new-table", &[]);
        Ok(self.let1(t, new_table, body))
    }
}
