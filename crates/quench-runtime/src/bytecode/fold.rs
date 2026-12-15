//! The one fold over an instruction graph. An analysis supplies its lattice, its transfer over one
//! instruction, the state each instruction starts with, and what an edge carries; `fold_cfg` solves
//! it to its fixpoint on the shared driver (`dataflow::solve`), in the direction its `Direction` says.
//! Successors come from `control_flow`; a backward fold derives predecessors from them.

use super::{ControlEdge, Successors};
use crate::dataflow::{self, Dataflow};
use quench_rows::Lattice;
use std::marker::PhantomData;

/// An instruction graph: `count` instructions, nodes `0..count`, and each one's successors with how
/// control reaches it. The fold adds a node at `count`, the end of the code, which has no successors;
/// a successor at `count` flows into it.
pub trait Cfg {
    /// The number of instructions.
    fn count(&self) -> usize;
    /// Visits each successor of the instruction at `pc`, with how control reaches it.
    fn successors(&self, pc: usize, visit: &mut dyn FnMut(usize, ControlEdge));
}

impl Cfg for Successors {
    fn count(&self) -> usize {
        self.starts().len().saturating_sub(1)
    }

    fn successors(&self, pc: usize, visit: &mut dyn FnMut(usize, ControlEdge)) {
        self.at(pc).for_each(|(successor, edge)| visit(successor, edge));
    }
}

/// What an analysis supplies to a fold over the lattice `L`.
pub trait Analysis<L: Lattice> {
    /// The output of the instruction at `pc` for the state `state` joined from the edges it flows in by.
    fn transfer(&mut self, pc: usize, state: &L) -> L;

    /// The state the instruction at `pc` starts with before any edge reaches it.
    fn seed(&self, _pc: usize) -> L {
        L::BOTTOM
    }

    /// The state an edge of kind `edge` carries from its source's output `out`. The default carries
    /// the output as is, which is the plain join; an analysis whose edges differ (a handler edge)
    /// overrides it.
    fn join_edge(&self, _edge: ControlEdge, out: &L) -> L {
        *out
    }
}

mod sealed {
    pub trait Sealed {}
}

/// The direction a fold runs in, as a type: `Forward` flows each output to the instructions it
/// reaches, `Backward` to the instructions that reach it.
pub trait Direction: sealed::Sealed {
    /// The output of each node's transfer at the fixpoint of `analysis` over `cfg`, by node.
    fn fold<L: Lattice, C: Cfg + ?Sized, A: Analysis<L>>(cfg: &C, analysis: &mut A) -> Vec<L>;
}

/// The direction of control: each instruction's output flows to its successors.
pub struct Forward;

/// The direction against control: each instruction's output flows to its predecessors.
pub struct Backward;

impl sealed::Sealed for Forward {}
impl sealed::Sealed for Backward {}

impl Direction for Forward {
    fn fold<L: Lattice, C: Cfg + ?Sized, A: Analysis<L>>(cfg: &C, analysis: &mut A) -> Vec<L> {
        run::<L, C, A, false>(cfg, analysis)
    }
}

impl Direction for Backward {
    fn fold<L: Lattice, C: Cfg + ?Sized, A: Analysis<L>>(cfg: &C, analysis: &mut A) -> Vec<L> {
        run::<L, C, A, true>(cfg, analysis)
    }
}

/// The fixpoint of `analysis` over `cfg` in direction `D`: each node's transfer output.
pub fn fold_cfg<L, D, C, A>(cfg: &C, analysis: &mut A) -> Vec<L>
where
    L: Lattice,
    D: Direction,
    C: Cfg + ?Sized,
    A: Analysis<L>,
{
    D::fold(cfg, analysis)
}

fn run<L: Lattice, C: Cfg + ?Sized, A: Analysis<L>, const BACKWARD: bool>(
    cfg: &C,
    analysis: &mut A,
) -> Vec<L> {
    let edges = Adjacency::of(cfg, BACKWARD);
    let mut flow = Flow::<L, A> {
        analysis,
        edges,
        lattice: PhantomData,
    };
    let states = if BACKWARD {
        dataflow::solve_backward(&mut flow)
    } else {
        dataflow::solve(&mut flow)
    };
    let analysis = flow.analysis;
    states
        .into_iter()
        .enumerate()
        .map(|(node, state)| {
            analysis.transfer(node, &state.expect("every node is seeded"))
        })
        .collect()
}

/// The edges a fold's driver reads: for each node, the nodes its output flows to, with the edge kind.
struct Adjacency {
    starts: Vec<usize>,
    targets: Vec<usize>,
    kinds: Vec<ControlEdge>,
}

impl Adjacency {
    fn of<C: Cfg + ?Sized>(cfg: &C, backward: bool) -> Self {
        let count = cfg.count();
        let mut pairs: Vec<(usize, usize, ControlEdge)> = Vec::new();
        for pc in 0..count {
            cfg.successors(pc, &mut |successor, edge| {
                if successor <= count {
                    pairs.push(if backward {
                        (successor, pc, edge)
                    } else {
                        (pc, successor, edge)
                    });
                }
            });
        }
        pairs.sort_by_key(|&(from, _, _)| from);
        let mut starts = vec![0; count + 2];
        for &(from, _, _) in &pairs {
            starts[from + 1] += 1;
        }
        for node in 0..=count {
            starts[node + 1] += starts[node];
        }
        Self {
            starts,
            targets: pairs.iter().map(|&(_, to, _)| to).collect(),
            kinds: pairs.iter().map(|&(_, _, edge)| edge).collect(),
        }
    }

    fn range(&self, node: usize) -> std::ops::Range<usize> {
        self.starts[node]..self.starts[node + 1]
    }
}

/// The driver's view of a fold: a node's state is the join of the outputs its edges carried in.
struct Flow<'a, L, A> {
    analysis: &'a mut A,
    edges: Adjacency,
    lattice: PhantomData<L>,
}

impl<L: Lattice, A: Analysis<L>> Dataflow for Flow<'_, L, A> {
    type State = L;

    fn blocks(&self) -> usize {
        self.edges.starts.len() - 1
    }

    fn edges(&self, block: usize) -> &[usize] {
        &self.edges.targets[self.edges.range(block)]
    }

    fn entry_state(&self, block: usize) -> Option<L> {
        Some(self.analysis.seed(block))
    }

    fn join(&self, into: &mut L, incoming: &L) -> bool {
        let joined = (*into).join(*incoming);
        let changed = joined != *into;
        *into = joined;
        changed
    }

    fn transfer(&mut self, block: usize, state: &L) -> L {
        self.analysis.transfer(block, state)
    }

    fn transfer_edge_at(&self, block: usize, index: usize, out: &L) -> L {
        let kind = self.edges.kinds[self.edges.starts[block] + index];
        self.analysis.join_edge(kind, out)
    }
}
