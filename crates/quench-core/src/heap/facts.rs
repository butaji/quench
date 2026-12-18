//! The facts on words: the lattices and the facts about values, as the term world holds them
//! (`fact.rs`). A word that is not interned (a tuple) is keyed by its content: a bucket per
//! `(kind, content hash)`, and `eq` picks the pair, so an equal tuple finds the fact about it.
//! The tables are copied from the term world at transfer and read back by `export_facts`.

use rustc_hash::FxHashMap;

use super::Heap;
use crate::domain::Domain;
use crate::kernel::Machine;
use crate::repr::word::{Boxed, Shape};

/// The three tables: a lattice's declared parents, its nodes (children and parents), and facts.
#[derive(Clone, Copy)]
pub(super) enum Table {
    Parents = 0,
    Nodes = 1,
    Values = 2,
}

/// `(kind, content hash)` to the `(key, value)` pairs in that bucket.
type Bucket = FxHashMap<(Boxed, u64), Vec<(Boxed, Boxed)>>;

#[derive(Default)]
pub(super) struct Registry {
    tables: [Bucket; 3],
}

impl Registry {
    /// The collector's strong roots: each table's kinds, and the lattices' keys and values. The
    /// `Values` facts are not roots: a fact is held while its subject is live (`held_mut`).
    pub(super) fn roots(&self, out: &mut Vec<Boxed>) {
        for (t, bucket) in self.tables.iter().enumerate() {
            for (&(kind, _), pairs) in bucket {
                out.push(kind);
                if t != Table::Values as usize {
                    for &(k, v) in pairs {
                        out.extend([k, v]);
                    }
                }
            }
        }
    }

    /// The `Values` facts as (subject, value) pairs, for the collector's ephemeron pass.
    pub(super) fn held(&self) -> impl Iterator<Item = &(Boxed, Boxed)> {
        self.tables[Table::Values as usize].values().flatten()
    }

    /// Drops the `Values` facts whose subject `keep` rejects, and the buckets left empty.
    pub(super) fn retain_held(&mut self, keep: impl Fn(Boxed) -> bool) {
        self.tables[Table::Values as usize].retain(|_, pairs| {
            pairs.retain(|&(subject, _)| keep(subject));
            !pairs.is_empty()
        });
    }
}

impl Heap {
    /// The value paired with `key` under `kind` in table `t`.
    pub(super) fn pair_get(&self, t: Table, kind: Boxed, key: Boxed) -> Option<Boxed> {
        let bucket = self.facts.tables[t as usize].get(&(kind, self.hash(key)))?;
        bucket.iter().find(|&&(k, _)| self.eq(k, key)).map(|&(_, v)| v)
    }

    /// Pairs `key` with `value` under `kind` in table `t`, replacing what it had.
    pub(super) fn pair_set(&mut self, t: Table, kind: Boxed, key: Boxed, value: Boxed) {
        let hash = self.hash(key);
        let at = self.facts.tables[t as usize].get(&(kind, hash)).and_then(|b| b.iter().position(|&(k, _)| self.eq(k, key)));
        let bucket = self.facts.tables[t as usize].entry((kind, hash)).or_default();
        match at {
            Some(i) => bucket[i].1 = value,
            None => bucket.push((key, value)),
        }
    }

    /// Declares `child ⊑ parent` in the lattice `kind`.
    fn declare(&mut self, kind: Boxed, child: Boxed, parent: Boxed) {
        self.pair_set(Table::Parents, kind, child, parent);
        for node in [child, parent] {
            self.pair_set(Table::Nodes, kind, node, node);
        }
    }

    /// Copies the lattices and the facts of `m` (transfer), so words start where the term world is.
    pub fn import_facts(&mut self, m: &Machine) {
        for (kind, child, parent) in m.facts.declarations() {
            let k = self.sym(m.store.name(kind));
            let c = self.from_term(&m.store, child);
            let p = self.from_term(&m.store, parent);
            self.declare(k, c, p);
        }
        for (subject, kind, value) in m.facts.held() {
            let k = self.sym(m.store.name(kind));
            let s = self.from_term(&m.store, subject);
            let v = self.from_term(&m.store, value);
            self.pair_set(Table::Values, k, s, v);
        }
    }

    /// Asserts every fact held on words into `m`, as `assert!` does (so a fact the term world
    /// already holds rises to the join, and its dependents retire). Facts about closures are not
    /// data and are not exported.
    pub fn export_facts(&self, m: &mut Machine) {
        let held: Vec<(Boxed, Boxed, Boxed)> = self.facts.tables[Table::Values as usize]
            .iter()
            .flat_map(|(&(kind, _), pairs)| pairs.iter().map(move |&(s, v)| (s, kind, v)))
            .collect();
        for (s, kind, v) in held {
            if !(self.plain(s) && self.plain(v)) {
                continue;
            }
            let subject = self.to_term(s, &mut m.store);
            let kind = self.to_term(kind, &mut m.store);
            let value = self.to_term(v, &mut m.store);
            crate::fact::learn(m, subject, kind, value);
        }
    }

    /// Whether `v` is data: no closure, not even inside a tuple.
    fn plain(&self, v: Boxed) -> bool {
        match v.shape() {
            Shape::Func(_) | Shape::Other => false,
            Shape::Tuple(i) => self.span(i).iter().all(|&x| self.plain(x)),
            _ => true,
        }
    }
}
