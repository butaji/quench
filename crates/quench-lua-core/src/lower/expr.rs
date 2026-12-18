//! Expressions: each lowers to one term whose value is a single Lua value.

use quench_core::term::T;
use quench_lua_syntax::ast::{BinOp, Expr, Span, UnOp};

use super::types::{Ty, typed_head};
use super::{Lowered, Lowerer};

impl Lowerer<'_> {
    pub(crate) fn expr(&mut self, e: &Expr) -> Lowered<T> {
        Ok(match e {
            Expr::Nil(_) | Expr::Bool(..) | Expr::Int(..) | Expr::Float(..) | Expr::Str(..) => self.constant(e),
            Expr::Vararg(span) => {
                let all = self.vararg(*span)?;
                self.app("lua-first", &[all])
            }
            Expr::Name(name, _) => self.name_ref(name),
            Expr::Paren(inner, _) => self.expr(inner)?,
            Expr::Call(call) => {
                let results = self.call(call)?;
                self.app("lua-first", &[results])
            }
            other => self.compound(other)?,
        })
    }

    /// A literal: nil, a boolean, a number or a string.
    fn constant(&mut self, e: &Expr) -> T {
        match e {
            Expr::Bool(b, _) => self.atom(if *b { "true" } else { "false" }),
            Expr::Int(i, _) => self.int(*i),
            Expr::Float(f, _) => self.store.f64(*f),
            Expr::Str(s, _) => self.bytes(s),
            _ => self.nil(),
        }
    }

    /// Operators, constructors and indexing.
    fn compound(&mut self, e: &Expr) -> Lowered<T> {
        match e {
            Expr::Unary { op, expr, .. } => self.unary(*op, expr),
            Expr::Binary { op, left, right, .. } => self.binary(*op, left, right),
            Expr::Table { fields, .. } => self.table(fields),
            Expr::Function(func) => self.function(&func.params, func.variadic, &func.body),
            Expr::Field { table, key, .. } => {
                let t = self.expr(table)?;
                let k = self.bytes(key.as_bytes());
                let (cells, site) = self.call_site();
                Ok(self.app("lua-index-site", &[cells, site, t, k]))
            }
            Expr::Index { table, key, .. } => {
                let k = self.expr(key)?;
                self.index_value(table, k)
            }
            _ => self.err(Span::default(), "internal: unexpected expression"),
        }
    }

    /// `(lua-index table key)`, or `(lua-index-tab table key)` when the table is proven to be one.
    fn index_value(&mut self, table: &Expr, key: T) -> Lowered<T> {
        let head = if self.type_of(table) == Ty::Table { "lua-index-tab" } else { "lua-index" };
        let t = self.expr(table)?;
        Ok(self.app(head, &[t, key]))
    }

    /// The list of all values of a multi-valued expression (a call or `...`); any other
    /// expression is a one-element list.
    pub(crate) fn multi(&mut self, e: &Expr) -> Lowered<T> {
        match e {
            Expr::Call(call) => self.call(call),
            Expr::Vararg(span) => self.vararg(*span),
            other => {
                let single = self.expr(other)?;
                Ok(self.runtime_list(&[single]))
            }
        }
    }

    /// `...` as the list of the function's varargs.
    pub(crate) fn vararg(&mut self, span: Span) -> Lowered<T> {
        match self.funcs.last().and_then(|f| f.vararg) {
            Some(sym) => Ok(sym),
            None => self.err(span, "cannot use '...' outside a vararg function"),
        }
    }

    /// A name read: a local, or else the global of that name.
    pub(crate) fn name_ref(&mut self, name: &str) -> T {
        match self.lookup(name) {
            Some(local) => self.read_local(&local),
            None => {
                let globals = self.atom("lua-globals");
                let key = self.bytes(name.as_bytes());
                let (cells, site) = self.call_site();
                self.app("lua-index-site", &[cells, site, globals, key])
            }
        }
    }

    fn unary(&mut self, op: UnOp, operand: &Expr) -> Lowered<T> {
        let v = self.expr(operand)?;
        Ok(match op {
            UnOp::Neg => self.app("lua-unm", &[v]),
            UnOp::Len => self.app("lua-len", &[v]),
            UnOp::BitNot => self.app("lua-bnot", &[v]),
            UnOp::Not => {
                let (no, yes) = (self.atom("false"), self.atom("true"));
                self.app("if", &[v, no, yes])
            }
        })
    }

    fn binary(&mut self, op: BinOp, left: &Expr, right: &Expr) -> Lowered<T> {
        match op {
            BinOp::And | BinOp::Or => self.logical(op, left, right),
            BinOp::Gt | BinOp::Ge => {
                // a > b is b < a, but a is still evaluated first.
                let (a, b) = (self.expr(left)?, self.expr(right)?);
                let (ta, tb) = (self.fresh("a"), self.fresh("b"));
                let head = if op == BinOp::Gt { "lua-lt" } else { "lua-le" };
                let cmp = self.app(head, &[tb, ta]);
                let inner = self.let1(tb, b, cmp);
                Ok(self.let1(ta, a, inner))
            }
            BinOp::Ne => {
                let (a, b) = (self.expr(left)?, self.expr(right)?);
                let eq = self.app("lua-eq", &[a, b]);
                let (no, yes) = (self.atom("false"), self.atom("true"));
                Ok(self.app("if", &[eq, no, yes]))
            }
            _ => {
                let typed = typed_head(op, self.type_of(left), self.type_of(right));
                let head = typed.unwrap_or_else(|| binary_head(op));
                let (a, b) = (self.expr(left)?, self.expr(right)?);
                Ok(self.app(head, &[a, b]))
            }
        }
    }

    /// `a and b` and `a or b`: the operand value itself, short-circuited.
    fn logical(&mut self, op: BinOp, left: &Expr, right: &Expr) -> Lowered<T> {
        let a = self.expr(left)?;
        let b = self.expr(right)?;
        let t = self.fresh("t");
        let (kept, other) = if op == BinOp::And { (b, t) } else { (t, b) };
        let test = self.app("if", &[t, kept, other]);
        Ok(self.let1(t, a, test))
    }
}

/// The DSL operation of each arithmetic, concatenation, comparison and bitwise operator.
const BINARY_HEADS: &[(BinOp, &str)] = &[
    (BinOp::Add, "lua-add"),
    (BinOp::Sub, "lua-sub"),
    (BinOp::Mul, "lua-mul"),
    (BinOp::Div, "lua-div"),
    (BinOp::IDiv, "lua-idiv"),
    (BinOp::Mod, "lua-mod"),
    (BinOp::Pow, "lua-pow"),
    (BinOp::Concat, "lua-concat"),
    (BinOp::Band, "lua-band"),
    (BinOp::Bor, "lua-bor"),
    (BinOp::Bxor, "lua-bxor"),
    (BinOp::Shl, "lua-shl"),
    (BinOp::Shr, "lua-shr"),
    (BinOp::Eq, "lua-eq"),
    (BinOp::Lt, "lua-lt"),
    (BinOp::Le, "lua-le"),
];

/// The DSL operation for a binary operator that `binary` applies to two evaluated operands.
fn binary_head(op: BinOp) -> &'static str {
    BINARY_HEADS.iter().find(|(o, _)| *o == op).map_or("lua-eq", |(_, head)| head)
}
