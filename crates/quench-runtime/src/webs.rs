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
use crate::bytecode::{Analysis, Cfg, ControlEdge, Forward, fold_cfg};
use quench_rows::Lattice;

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

/// The reaching state of a row: whether control from row 0 reaches it, and the definitions reaching it. Joining
/// unions the definitions (widening the shorter row with zeros) and ORs the reach; `TOP` and `BOTTOM` have no
/// width of their own, so the fold only ever joins rows seeded at the region's width.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Reach {
    reached: bool,
    bits: Vec<u64>,
}

impl Lattice for Reach {
    const TOP: Self = Self {
        reached: true,
        bits: Vec::new(),
    };
    const BOTTOM: Self = Self {
        reached: false,
        bits: Vec::new(),
    };

    fn join(mut self, other: Self) -> Self {
        self.reached |= other.reached;
        if self.bits.len() < other.bits.len() {
            self.bits.resize(other.bits.len(), 0);
        }
        for (word, incoming) in self.bits.iter_mut().zip(&other.bits) {
            *word |= incoming;
        }
        self
    }

    fn meet(mut self, other: Self) -> Self {
        self.reached &= other.reached;
        for (index, word) in self.bits.iter_mut().enumerate() {
            *word &= other.bits.get(index).copied().unwrap_or(0);
        }
        self
    }
}

/// The rows of a region and the leaves it reaches, as the fold's graph: row `r` is node `r`, and the leaf at
/// `leaf_pcs[i]` is node `count + i`, which has no successors.
struct Graph<'a> {
    count: usize,
    leaf_pcs: &'a [u32],
    successors: &'a dyn Fn(usize, &mut dyn FnMut(Next)),
}

impl Graph<'_> {
    fn node(&self, next: Next) -> usize {
        match next {
            Next::Row(row) => row,
            Next::Leave(pc) => {
                let leaf = self.leaf_pcs.binary_search(&pc).expect("a collected leave PC");
                self.count + leaf
            }
        }
    }
}

impl Cfg for Graph<'_> {
    fn count(&self) -> usize {
        self.count + self.leaf_pcs.len()
    }

    fn successors(&self, pc: usize, visit: &mut dyn FnMut(usize, ControlEdge)) {
        if pc < self.count {
            (self.successors)(pc, &mut |next| visit(self.node(next), ControlEdge::Normal));
        }
    }
}

/// Reaching definitions as an analysis: a row's transfer kills and generates its bits, a leaf passes its state on.
/// A gated fold runs a row only where control from row 0 reaches it; an ungated one runs every row, from the
/// seeds that give the rows control never reaches their own entry.
struct Spread<'a> {
    count: usize,
    transfer: &'a dyn Fn(usize, &mut [u64]),
    seeds: Vec<Reach>,
    gated: bool,
}

impl Analysis<Reach> for Spread<'_> {
    fn transfer(&mut self, pc: usize, state: &Reach) -> Reach {
        let mut out = state.clone();
        if pc < self.count && (!self.gated || state.reached) {
            (self.transfer)(pc, &mut out.bits);
        }
        out
    }

    fn seed(&self, pc: usize) -> Reach {
        self.seeds.get(pc).cloned().unwrap_or(Reach::BOTTOM)
    }
}

/// Forward reaching definitions over `count` rows of states `bits` wide, on the fold. Row 0 is entered with
/// `seed`; `transfer` turns a row's incoming state into its outgoing one (its kills and definitions), and
/// `successors` names where control goes after a row. Where `reseed` holds, a row control never reaches is taken
/// as entered with `seed` (its definitions must exist though they never run); `reached` stays false for them.
pub fn solve(
    count: usize,
    bits: usize,
    seed: &[u64],
    transfer: &dyn Fn(usize, &mut [u64]),
    successors: &dyn Fn(usize, &mut dyn FnMut(Next)),
    reseed: bool,
) -> Reaching {
    if count == 0 {
        return empty_reaching(count, bits, successors);
    }
    let leaf_pcs = leaf_pcs_of(count, successors);
    let nodes = count + leaf_pcs.len();
    let (states, reached) = {
        let graph = Graph {
            count,
            leaf_pcs: &leaf_pcs,
            successors,
        };
        define(&graph, transfer, seed, reseed)
    };
    let mut flow = Reaching {
        rows: BitRows::new(count, bits),
        leaves: BitRows::new(leaf_pcs.len(), bits),
        leaf_pcs,
        reached,
    };
    for (node, state) in states.iter().enumerate().take(nodes) {
        if node < count {
            flow.rows.join(node, &state.bits);
        } else {
            flow.leaves.join(node - count, &state.bits);
        }
    }
    flow
}

/// The fold's states by node (rows, then leaves) and the rows control reaches. The gated fold finds the reached
/// rows; where `reseed` holds, an ungated fold runs again with the unreached rows entered with `seed`.
fn define(
    graph: &Graph,
    transfer: &dyn Fn(usize, &mut [u64]),
    seed: &[u64],
    reseed: bool,
) -> (Vec<Reach>, BitSet) {
    let entered = Reach {
        reached: true,
        bits: seed.to_vec(),
    };
    let mut seeds = vec![zeroed(seed.len(), false); graph.count()];
    seeds[0] = entered.clone();
    let mut spread = Spread {
        count: graph.count,
        transfer,
        seeds,
        gated: true,
    };
    let gated = fold_cfg::<Reach, Forward, _, _>(graph, &mut spread);
    let reached = BitSet::from_fn(graph.count, |row| gated[row].reached);
    if !reseed {
        return (gated, reached);
    }
    spread.seeds = reseeds(graph, &reached, seed);
    spread.gated = false;
    (fold_cfg::<Reach, Forward, _, _>(graph, &mut spread), reached)
}

/// The entries of an ungated fold: row 0 and each row control does not reach enter with `seed`, unreached;
/// the reached rows and the leaves start empty.
fn reseeds(graph: &Graph, reached: &BitSet, seed: &[u64]) -> Vec<Reach> {
    (0..graph.count())
        .map(|node| {
            let unreached = node < graph.count && !reached.contains(node);
            if node == 0 || unreached {
                Reach {
                    reached: node == 0,
                    bits: seed.to_vec(),
                }
            } else {
                zeroed(seed.len(), false)
            }
        })
        .collect()
}

fn zeroed(words: usize, reached: bool) -> Reach {
    Reach {
        reached,
        bits: vec![0; words],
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

#[cfg(test)]
mod tests;
