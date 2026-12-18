//! Static types of Lua expressions: the facts the lowering proves once, and reads wherever it
//! lowers an operation on the value, so the operation needs no check at run time.
//!
//! A local has a fact only when no assignment in the chunk reassigns its name
//! (`Lowerer::assigned`): such a local is bound once, so its value keeps the type of its
//! initializer. Any other local is `Unknown`, and so is every value without a proof.

use quench_lua_syntax::ast::{BinOp, Expr, UnOp};

use super::Lowerer;

/// What is proven of a value: an integer, a float, a table, or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ty {
    Int,
    Float,
    Table,
    Unknown,
}

impl Lowerer<'_> {
    /// The type of `e` in the current scope.
    pub(crate) fn type_of(&self, e: &Expr) -> Ty {
        match e {
            Expr::Int(..) => Ty::Int,
            Expr::Float(..) => Ty::Float,
            Expr::Table { .. } => Ty::Table,
            Expr::Paren(inner, _) => self.type_of(inner),
            Expr::Name(name, _) => self.lookup(name).map_or(Ty::Unknown, |local| local.ty),
            Expr::Unary { op: UnOp::Neg, expr, .. } => negated(self.type_of(expr)),
            Expr::Binary { op, left, right, .. } => binary(*op, self.type_of(left), self.type_of(right), right),
            _ => Ty::Unknown,
        }
    }
}

/// The type of `-x`: a number keeps its kind.
fn negated(t: Ty) -> Ty {
    match t {
        Ty::Int | Ty::Float => t,
        _ => Ty::Unknown,
    }
}

/// The type of `a op b` from the types of its operands; `right` is the expression of `b`, which
/// makes `//` and `%` integer when it is a nonzero integer constant (no error, no metamethod).
fn binary(op: BinOp, a: Ty, b: Ty, right: &Expr) -> Ty {
    match (op, a, b) {
        (BinOp::Add | BinOp::Sub | BinOp::Mul, Ty::Int, Ty::Int) => Ty::Int,
        (BinOp::Add | BinOp::Sub | BinOp::Mul, Ty::Int | Ty::Float, Ty::Int | Ty::Float) => Ty::Float,
        (BinOp::IDiv | BinOp::Mod, Ty::Int, Ty::Int) if nonzero_int(right) => Ty::Int,
        _ => Ty::Unknown,
    }
}

fn nonzero_int(e: &Expr) -> bool {
    matches!(e, Expr::Int(k, _) if *k != 0)
}

/// The core operation that computes `a op b` on operands of these proven types, when the core
/// has one that needs no check: integer arithmetic and comparison, and float `+ - *` (its
/// comparisons fault on NaN, so they stay with `lua.qc`).
pub(crate) fn typed_head(op: BinOp, a: Ty, b: Ty) -> Option<&'static str> {
    match (a, b, op) {
        (Ty::Int, Ty::Int, BinOp::Add) | (Ty::Float, Ty::Float, BinOp::Add) => Some("+"),
        (Ty::Int, Ty::Int, BinOp::Sub) | (Ty::Float, Ty::Float, BinOp::Sub) => Some("-"),
        (Ty::Int, Ty::Int, BinOp::Mul) | (Ty::Float, Ty::Float, BinOp::Mul) => Some("*"),
        (Ty::Int, Ty::Int, BinOp::Eq) => Some("eq"),
        (Ty::Int, Ty::Int, BinOp::Lt) => Some("<"),
        (Ty::Int, Ty::Int, BinOp::Le) => Some("<="),
        _ => None,
    }
}
