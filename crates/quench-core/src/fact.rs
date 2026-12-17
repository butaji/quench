//! Fact: what is known about a term, in a lattice that only rises.
//!
//! A lattice is data: a set of `(child parent)` edges per kind, declared in the DSL with
//! `(lattice kind (child parent) ...)`. The one node without a parent is top (nothing known
//! beyond "anything"); an absent fact is bottom. A value that is not itself a declared node
//! (a constant such as `5`) sits under its class (`int`, `f64`, `sym`, `bytes`, `list`), so
//! constant facts and type facts share one lattice.
//!
//! Facts are reactive: a term that relied on a fact (a residual, a compiled block, an enabled
//! rule) subscribes with `depend`. When the fact rises, every subscriber is retired, the
//! smallest enclosing term whose signature broke (decision 20). Nothing checks a fact on use.
//!
//! The order and the join are written once, over `Domain` (`lub`, `below`, `learn`). A world
//! supplies its tables: the term world `Facts` (here), the word world `heap/facts.rs`.

use rustc_hash::{FxHashMap, FxHashSet};

use crate::domain::Domain;
use crate::image::{In, Out};
use crate::term::{Sym, T};

/// A fact's address: the term it is about and the kind of knowledge.
pub type Key = (T, Sym);

/// The term world's tables: the lattices and the facts about terms.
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

    /// The node declared directly above `v` in `kind`, or `None` when none is declared.
    #[must_use]
    pub fn parent_of(&self, kind: Sym, v: T) -> Option<T> {
        self.parents.get(&(kind, v)).copied()
    }

    /// Whether `v` is a node of `kind`: declared as a child or as a parent.
    #[must_use]
    pub fn declared(&self, kind: Sym, v: T) -> bool {
        self.parents.contains_key(&(kind, v)) || self.parents.iter().any(|(&(k, _), &p)| k == kind && p == v)
    }

    /// Every declaration `(kind, child, parent)`.
    pub fn declarations(&self) -> impl Iterator<Item = (Sym, T, T)> + '_ {
        self.parents.iter().map(|(&(kind, child), &parent)| (kind, child, parent))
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

    /// Stores `value` as the fact about `subject` in `kind`, without a join.
    pub fn set(&mut self, subject: T, kind: Sym, value: T) {
        self.values.insert((subject, kind), value);
    }

    /// `dependent` rests on the fact at `key` as it is now.
    pub fn depend(&mut self, key: Key, dependent: T) {
        self.dependents.entry(key).or_default().push(dependent);
    }

    /// The fact at `key` rose: its dependents retire.
    pub fn retire_dependents(&mut self, key: Key) {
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

    /// Writes every declaration, fact, dependency and retirement to `out` (the boot image).
    pub fn encode(&self, out: &mut Out) {
        out.count(self.parents.len());
        for (&(kind, child), &parent) in &self.parents {
            out.sym(kind);
            out.t(child);
            out.t(parent);
        }
        out.count(self.values.len());
        for (&(subject, kind), &value) in &self.values {
            out.t(subject);
            out.sym(kind);
            out.t(value);
        }
        out.count(self.dependents.len());
        for (&(term, kind), deps) in &self.dependents {
            out.t(term);
            out.sym(kind);
            out.count(deps.len());
            deps.iter().for_each(|&d| out.t(d));
        }
        out.count(self.retired.len());
        self.retired.iter().for_each(|&t| out.t(t));
        out.count(self.retire_log.len());
        self.retire_log.iter().for_each(|&t| out.t(t));
    }

    /// Reads back what `encode` wrote; `None` when the input is malformed.
    pub fn decode(input: &mut In) -> Option<Self> {
        let mut f = Self::new();
        for _ in 0..input.count()? {
            let (kind, child, parent) = (input.sym()?, input.t()?, input.t()?);
            f.parents.insert((kind, child), parent);
        }
        for _ in 0..input.count()? {
            let (subject, kind, value) = (input.t()?, input.sym()?, input.t()?);
            f.values.insert((subject, kind), value);
        }
        for _ in 0..input.count()? {
            let (term, kind) = (input.t()?, input.sym()?);
            let deps = (0..input.count()?).map(|_| input.t()).collect::<Option<Vec<T>>>()?;
            f.dependents.insert((term, kind), deps);
        }
        f.retired = (0..input.count()?).map(|_| input.t()).collect::<Option<FxHashSet<T>>>()?;
        f.retire_log = (0..input.count()?).map(|_| input.t()).collect::<Option<Vec<T>>>()?;
        Some(f)
    }
}

/// The class a value sits under: `int`, `f64`, `sym`, `bytes` or `list`. A closure is a list
/// in the term world, so it is one here too. `None` for a word that is no value of the DSL.
fn class_name<D: Domain>(d: &D, v: D::Value) -> Option<&'static str> {
    if d.as_int(v).is_some() {
        Some("int")
    } else if d.as_f64(v).is_some() {
        Some("f64")
    } else if d.is_sym(v) {
        Some("sym")
    } else if d.as_bytes(v).is_some() {
        Some("bytes")
    } else if d.items(v).is_some() || d.is_fn(v) {
        Some("list")
    } else {
        None
    }
}

/// The node directly above `v` in `kind`: its declared parent, else its class, unless it is a
/// declared node itself (a top, when it is a symbol). `None` at top.
fn parent<D: Domain>(d: &mut D, kind: D::Value, v: D::Value) -> Option<D::Value> {
    if let Some(p) = d.lattice_parent(kind, v) {
        return Some(p);
    }
    if d.is_sym(v) && d.lattice_declares(kind, v) {
        return None;
    }
    let name = class_name(d, v)?;
    let class = d.sym(name);
    (!d.eq(class, v)).then_some(class)
}

/// `v` and every node above it, nearest first.
fn ancestors<D: Domain>(d: &mut D, kind: D::Value, v: D::Value) -> Vec<D::Value> {
    let mut chain = vec![v];
    let mut at = v;
    while let Some(p) = parent(d, kind, at) {
        chain.push(p);
        at = p;
    }
    chain
}

/// `a ⊑ b` in `kind`: `b` is `a` or above it.
pub fn below<D: Domain>(d: &mut D, kind: D::Value, a: D::Value, b: D::Value) -> bool {
    let above = ancestors(d, kind, a);
    above.iter().any(|&x| d.eq(x, b))
}

/// The least node above both `a` and `b` in `kind`.
pub fn lub<D: Domain>(d: &mut D, kind: D::Value, a: D::Value, b: D::Value) -> D::Value {
    let above_a = ancestors(d, kind, a);
    let above_b = ancestors(d, kind, b);
    above_a
        .iter()
        .copied()
        .find(|&x| above_b.iter().any(|&y| d.eq(x, y)))
        .unwrap_or_else(|| above_b.last().copied().unwrap_or(b))
}

/// Learns `value` about `subject` in `kind`. The fact rises to the join of what was known and
/// `value`; when it rose, its dependents retire (`Domain::fact_rose`). Returns the fact now held.
pub fn learn<D: Domain>(d: &mut D, subject: D::Value, kind: D::Value, value: D::Value) -> D::Value {
    let Some(old) = d.fact_get(subject, kind) else {
        d.fact_set(subject, kind, value);
        return value;
    };
    let new = lub(d, kind, old, value);
    if !d.eq(new, old) {
        d.fact_set(subject, kind, new);
        d.fact_rose(subject, kind);
    }
    new
}
