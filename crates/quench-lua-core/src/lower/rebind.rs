//! Rebinding. A plain local is never mutated: an assignment binds a new DSL symbol for the rest
//! of the block, and a compound statement that assigns outer locals returns their final values
//! as a state list, which the rest of the block binds. The partial evaluator then sees every
//! value under its own binding, with its type.

use quench_core::term::T;
use quench_lua_syntax::ast::{Expr, LValue, Stmt};

use super::analysis;
use super::stmt::Place;
use super::{Lowered, Lowerer, Tail};

/// Whether a statement is one whose value is a state list (see `Lowerer::compound`).
fn is_compound(stmt: &Stmt) -> bool {
    matches!(
        stmt,
        Stmt::Do { .. } | Stmt::If { .. } | Stmt::While { .. } | Stmt::Repeat { .. } | Stmt::ForNum { .. } | Stmt::ForIn { .. }
    )
}

fn is_loop(stmt: &Stmt) -> bool {
    matches!(stmt, Stmt::While { .. } | Stmt::Repeat { .. } | Stmt::ForNum { .. } | Stmt::ForIn { .. })
}

impl Lowerer<'_> {
    /// A statement that binds names for the rest of its block: an assignment, a function
    /// declaration of a plain local, or a compound statement that assigns plain locals. The
    /// result nests `rest`; `None` leaves the statement to `stmt`.
    pub(crate) fn rebinding(&mut self, stmt: &Stmt, rest: &[Stmt], tail: Tail<'_>) -> Lowered<Option<T>> {
        match stmt {
            Stmt::Assign { targets, values, .. } => self.assign_rest(targets, values, rest, tail).map(Some),
            Stmt::FuncDecl { path, method: None, func } if path.len() == 1 && self.is_promoted(&path[0]) => {
                let closure = self.function(&func.params, func.variadic, &func.body)?;
                let sym = self.fresh("f");
                let bound = self.bind_rest(&[(path[0].clone(), sym)], rest, tail)?;
                Ok(Some(self.let1(sym, closure, bound)))
            }
            _ => self.compound_rest(stmt, rest, tail),
        }
    }

    /// Multiple assignment, then the rest of the block. A plain local is rebound to the value
    /// temporary of its target; any other target is stored.
    pub(crate) fn assign_rest(&mut self, targets: &[LValue], values: &[Expr], rest: &[Stmt], tail: Tail<'_>) -> Lowered<T> {
        let mut pre = Vec::new();
        let places = self.assign_places(targets, &mut pre)?;
        let (list_bind, inits) = self.value_inits(targets.len(), values)?;
        let mut value_binds = Vec::with_capacity(inits.len());
        let mut sets = Vec::with_capacity(places.len() + 1);
        let mut promoted = Vec::new();
        for (place, init) in places.iter().zip(inits) {
            let tmp = self.fresh("val");
            value_binds.push((tmp, init));
            match place {
                Place::Promoted(name) => promoted.push((name.clone(), tmp)),
                other => sets.push(self.store_place(other, tmp)?),
            }
        }
        sets.push(self.bind_rest(&promoted, rest, tail)?);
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

    /// Brings each name into scope as a plain local bound to its symbol, then lowers `rest`.
    fn bind_rest(&mut self, pairs: &[(String, T)], rest: &[Stmt], tail: Tail<'_>) -> Lowered<T> {
        for (name, sym) in pairs {
            self.push_local(name, *sym);
        }
        self.seq(rest, tail)
    }

    /// The outer plain locals a statement assigns, sorted by name.
    fn outer_state(&self, stmt: &Stmt) -> Vec<String> {
        let mut names: Vec<String> = analysis::assigned_in(stmt).into_iter().filter(|n| self.is_promoted(n)).collect();
        names.sort();
        names
    }

    /// A compound statement that assigns outer plain locals: its state is bound for the rest.
    fn compound_rest(&mut self, stmt: &Stmt, rest: &[Stmt], tail: Tail<'_>) -> Lowered<Option<T>> {
        if !is_compound(stmt) {
            return Ok(None);
        }
        let names = self.outer_state(stmt);
        if names.is_empty() {
            return Ok(None);
        }
        let value = self.control(stmt, &names)?;
        let state = self.fresh("st");
        let syms: Vec<T> = names.iter().map(|_| self.fresh("s")).collect();
        let pairs: Vec<(String, T)> = names.iter().cloned().zip(syms.iter().copied()).collect();
        let mut out = self.bind_rest(&pairs, rest, tail)?;
        // A loop's value is `(done . state)`, so its state starts one item later.
        let offset = i64::from(is_loop(stmt));
        for (j, sym) in syms.into_iter().enumerate().rev() {
            let index = self.int(i64::try_from(j).unwrap_or(i64::MAX) + offset);
            let item = self.app("lua-arg", &[state, index]);
            out = self.let1(sym, item, out);
        }
        Ok(Some(self.let1(state, value, out)))
    }
}
