//! The engine's one builder of webs: definitions joined where one value of a register meets
//! another, as register allocators build them. Three analyses used to build their own (the Wasm
//! raw-register webs, the b-jit region's renaming and the u-jit loop region's value identities),
//! each with its own union-find and its own reaching-definitions fixpoint; they now share these.
//!
//! - `DefSets` is the union-find over definition nodes.
//! - `solve` runs forward reaching definitions over rows of a flat region whose states are bit
//!   rows (`bitset::BitRows`): each row kills and generates its own bits, and control goes to a
//!   row or leaves to a PC outside, whose incoming states it keeps as well.

use crate::bitset::{BitRows, BitSet};

/// Union-find over definition nodes, numbered from 0.
#[derive(Clone, Debug, Default)]
pub struct DefSets {
    parent: Vec<u32>,
}

impl DefSets {
    /// `count` nodes, each its own set.
    pub fn new(count: usize) -> Self {
        Self {
            parent: (0..count as u32).collect(),
        }
    }

    /// A new node, its own set.
    pub(crate) fn add(&mut self) -> usize {
        let node = self.parent.len();
        self.parent.push(node as u32);
        node
    }

    /// The nodes there are.
    pub fn len(&self) -> usize {
        self.parent.len()
    }

    /// Whether there are no nodes.
    pub fn is_empty(&self) -> bool {
        self.parent.is_empty()
    }

    /// The root of `node`'s set, without shortening its path.
    pub fn find(&self, mut node: usize) -> usize {
        while self.parent[node] as usize != node {
            node = self.parent[node] as usize;
        }
        node
    }

    /// The root of `node`'s set, halving its path on the way.
    pub fn root(&mut self, mut node: usize) -> usize {
        while self.parent[node] as usize != node {
            let grand = self.parent[self.parent[node] as usize];
            self.parent[node] = grand;
            node = grand as usize;
        }
        node
    }

    /// Joins the sets of `keep` and `other`; `keep`'s root stays the root. The roots joined
    /// (kept, absorbed), or `None` where they were one set already.
    pub fn union(&mut self, keep: usize, other: usize) -> Option<(usize, usize)> {
        let (keep, other) = (self.root(keep), self.root(other));
        (keep != other).then(|| {
            self.parent[other] = keep as u32;
            (keep, other)
        })
    }

    /// Joins every node of `nodes` into the first one's set; the first, if any.
    pub fn join_all(&mut self, nodes: impl IntoIterator<Item = usize>) -> Option<usize> {
        let mut nodes = nodes.into_iter();
        let first = nodes.next()?;
        for other in nodes {
            self.union(first, other);
        }
        Some(first)
    }
}

/// Where control goes after a row: a row of the region, or a PC outside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Row(usize),
    Leave(u32),
}

/// The definitions reaching each row, and each PC outside the region control leaves to.
pub struct Reaching {
    pub(crate) rows: BitRows,
    /// The PCs outside the region control leaves to, ascending.
    pub leaf_pcs: Vec<u32>,
    /// Per leaf PC (by its index in `leaf_pcs`), the definitions reaching it.
    pub leaves: BitRows,
    /// Per row, whether control from the first row reaches it.
    pub reached: BitSet,
}

impl Reaching {
    /// The definitions reaching row `row`.
    pub fn row(&self, row: usize) -> &[u64] {
        self.rows.row(row)
    }
}

/// Whether `bit` is set in `words`.
pub fn has(words: &[u64], bit: usize) -> bool {
    crate::bitset::words_contain(words, bit)
}

/// Sets `bit` in `words`.
pub fn set(words: &mut [u64], bit: usize) {
    words[bit / crate::bitset::WORD_BITS] |= 1 << (bit % crate::bitset::WORD_BITS);
}

/// The set bits of `words`, ascending.
pub fn members(words: &[u64]) -> impl Iterator<Item = usize> + '_ {
    words
        .iter()
        .enumerate()
        .flat_map(|(index, word)| crate::bitset::word_members(index, *word))
}

/// Forward reaching definitions over `count` rows of states `bits` wide. Row 0 is entered with
/// `seed`; `transfer` turns a row's incoming state into its outgoing one (its kills and
/// definitions), and `successors` names where control goes after a row. Where `reseed` holds, a
/// row control never reaches is taken as entered with `seed` (its definitions must exist though
/// they never run), and so are the rows it reaches; `reached` stays false for them.
pub fn solve(
    count: usize,
    bits: usize,
    seed: &[u64],
    transfer: &dyn Fn(usize, &mut [u64]),
    successors: &dyn Fn(usize, &mut dyn FnMut(Next)),
    reseed: bool,
) -> Reaching {
    let mut flow = empty_reaching(count, bits, successors);
    if count == 0 {
        return flow;
    }
    let mut visited = BitSet::new(count);
    let mut out = seed.to_vec();
    let mut work = vec![0];
    flow.rows.join(0, seed);
    let mut first = true;
    loop {
        propagate(
            &mut flow,
            &mut visited,
            &mut work,
            &mut out,
            first,
            transfer,
            successors,
        );
        first = false;
        let Some(row) = unreached_seed_row(reseed, &visited) else {
            return flow;
        };
        flow.rows.join(row, seed);
        work.push(row);
    }
}

/// The reaching state before any row is reached: no rows joined, and the leaves the
/// successors of `count` rows leave the function to.
fn empty_reaching(
    count: usize,
    bits: usize,
    successors: &dyn Fn(usize, &mut dyn FnMut(Next)),
) -> Reaching {
    let leaf_pcs = leaf_pcs_of(count, successors);
    Reaching {
        rows: BitRows::new(count, bits),
        leaves: BitRows::new(leaf_pcs.len(), bits),
        leaf_pcs,
        reached: BitSet::new(count),
    }
}

/// The first row no propagation has visited, when `reseed` takes such rows as entered.
fn unreached_seed_row(reseed: bool, visited: &BitSet) -> Option<usize> {
    reseed
        .then(|| (0..visited.len()).find(|&row| !visited.contains(row)))
        .flatten()
}

/// The sorted, distinct PCs the rows' successors leave the function to (`Next::Leave`).
fn leaf_pcs_of(count: usize, successors: &dyn Fn(usize, &mut dyn FnMut(Next))) -> Vec<u32> {
    let mut leaf_pcs = Vec::new();
    for row in 0..count {
        successors(row, &mut |next| {
            if let Next::Leave(pc) = next {
                leaf_pcs.push(pc)
            }
        });
    }
    leaf_pcs.sort_unstable();
    leaf_pcs.dedup();
    leaf_pcs
}

/// Drains the work list: each row's transfer on its reaching set is joined into its successors and
/// their leaves, marking the rows it visits (and, on the first pass, `reached`).
fn propagate(
    flow: &mut Reaching,
    visited: &mut BitSet,
    work: &mut Vec<usize>,
    out: &mut [u64],
    first: bool,
    transfer: &dyn Fn(usize, &mut [u64]),
    successors: &dyn Fn(usize, &mut dyn FnMut(Next)),
) {
    while let Some(row) = work.pop() {
        visited.insert(row);
        if first {
            flow.reached.insert(row);
        }
        out.copy_from_slice(flow.rows.row(row));
        transfer(row, out);
        successors(row, &mut |next| match next {
            Next::Row(next) => {
                if flow.rows.join(next, out) || !visited.contains(next) {
                    visited.insert(next);
                    work.push(next);
                }
            }
            Next::Leave(pc) => {
                let leaf = flow
                    .leaf_pcs
                    .binary_search(&pc)
                    .expect("a collected leave PC");
                flow.leaves.join(leaf, out);
            }
        });
    }
}

#[cfg(test)]
mod tests;
