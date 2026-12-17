//! Fact: what is known about a term, in a lattice that only rises.
//!
//! A lattice is data: a set of `(child parent)` edges per kind, declared in the DSL with
//! `(lattice kind (child parent) ...)`. The one node without a parent is top (nothing known
//! beyond "anything"); an absent fact is bottom. A value that is not itself a declared node
//! (a constant such as `5`) sits under its class (`int`, `f64`, `sym`, `list`), so constant
//! facts and type facts share one lattice.
//!
//! Facts are reactive: a term that relied on a fact (a residual, a compiled block, an enabled
//! rule) subscribes with `depend`. When the fact rises, every subscriber is retired, the
//! smallest enclosing term whose signature broke (decision 20). Nothing checks a fact on use.

use rustc_hash::{FxHashMap, FxHashSet};

use crate::term::{Node, Store, Sym, T};

/// A fact's address: the term it is about and the kind of knowledge.
pub type Key = (T, Sym);

#[derive(Default)]
pub struct Facts {
    parents: FxHashMap<(Sym, T), T>,
    values: FxHashMap<Key, T>,
    dependents: FxHashMap<Key, Vec<T>>,
    retired: FxHashSet<T>,
    /// Retirements in order, for whoever evicts what they name (the memo, the rule set).
    pub retire_log: Vec<T>,
}

impl Facts {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Every term the facts name (see `Machine::roots`).
    pub fn roots(&self, out: &mut Vec<T>) {
        for (&(_, child), &parent) in &self.parents {
            out.extend([child, parent]);
        }
        for (&(term, _), &value) in &self.values {
            out.extend([term, value]);
        }
        for (&(term, _), deps) in &self.dependents {
            out.push(term);
            out.extend_from_slice(deps);
        }
        out.extend(self.retired.iter().copied());
        out.extend_from_slice(&self.retire_log);
    }

    /// Declares `child ⊑ parent` in the lattice `kind`.
    pub fn declare(&mut self, kind: Sym, child: T, parent: T) {
        self.parents.insert((kind, child), parent);
    }

    /// The node directly above `v` in `kind`, or `None` at top.
    fn parent(&self, store: &mut Store, kind: Sym, v: T) -> Option<T> {
        if let Some(&p) = self.parents.get(&(kind, v)) {
            return Some(p);
        }
        let class = match store.node(v) {
            Node::Int(_) => "int",
            Node::F64(_) => "f64",
            Node::Sym(_) if self.declared(kind, v) => return None,
            Node::Sym(_) => "sym",
            Node::Bytes(_) => "bytes",
            Node::List(_) => "list",
        };
        let class = store.atom(class);
        (class != v).then_some(class)
    }

    fn declared(&self, kind: Sym, v: T) -> bool {
        self.parents.contains_key(&(kind, v)) || self.parents.values().any(|&p| p == v)
    }

    fn ancestors(&self, store: &mut Store, kind: Sym, v: T) -> Vec<T> {
        let mut chain = vec![v];
        let mut at = v;
        while let Some(p) = self.parent(store, kind, at) {
            chain.push(p);
            at = p;
        }
        chain
    }

    /// `a ⊑ b`: `b` is `a` or above it.
    pub fn leq(&self, store: &mut Store, kind: Sym, a: T, b: T) -> bool {
        self.ancestors(store, kind, a).contains(&b)
    }

    /// The least node above both `a` and `b`.
    pub fn join(&self, store: &mut Store, kind: Sym, a: T, b: T) -> T {
        let above_a = self.ancestors(store, kind, a);
        let above_b = self.ancestors(store, kind, b);
        above_a.iter().copied().find(|x| above_b.contains(x)).unwrap_or_else(|| above_b.last().copied().unwrap_or(b))
    }

    /// Every fact held: `(subject, kind, value)`, for the library cache.
    pub fn held(&self) -> impl Iterator<Item = (T, Sym, T)> + '_ {
        self.values.iter().map(|(&(subject, kind), &value)| (subject, kind, value))
    }

    /// What is known about `subject` in `kind`, or `None` (bottom).
    #[must_use]
    pub fn get(&self, subject: T, kind: Sym) -> Option<T> {
        self.values.get(&(subject, kind)).copied()
    }

    /// Learns `value` about `subject`. The fact rises to the join of what was known and
    /// `value`; if it rose, its dependents retire. Returns the fact now held.
    pub fn assert(&mut self, store: &mut Store, subject: T, kind: Sym, value: T) -> T {
        let key = (subject, kind);
        let Some(old) = self.values.get(&key).copied() else {
            self.values.insert(key, value);
            return value;
        };
        let new = self.join(store, kind, old, value);
        if new != old {
            self.values.insert(key, new);
            self.retire_dependents(key);
        }
        new
    }

    /// `dependent` rests on the fact at `key` as it is now.
    pub fn depend(&mut self, key: Key, dependent: T) {
        self.dependents.entry(key).or_default().push(dependent);
    }

    fn retire_dependents(&mut self, key: Key) {
        for dependent in self.dependents.remove(&key).unwrap_or_default() {
            self.retire(dependent);
        }
    }

    /// Retires `dependent` explicitly (a kernel primitive, `retire`).
    pub fn retire(&mut self, dependent: T) {
        if self.retired.insert(dependent) {
            self.retire_log.push(dependent);
        }
    }

    #[must_use]
    pub fn is_retired(&self, dependent: T) -> bool {
        self.retired.contains(&dependent)
    }
}
