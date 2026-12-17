//! The one fold over an instruction graph. An analysis supplies its lattice, its transfer over one
//! instruction, the state each instruction starts with, and what an edge carries; `fold_cfg` solves
//! it to its fixpoint on the shared driver (`dataflow::solve`), in the direction its `Direction` says.
//! Successors come from `control_flow`; a backward fold derives predecessors from them.

use super::control_flow::Csr;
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
    /// Repeated visits must enumerate the same edges.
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
        out.clone()
    }

    /// The receiving node in fold order. In a backward fold this is the
    /// instruction whose successor supplied `out`. Distributive transfers
    /// can project each incoming edge directly into the receiving lattice.
    fn join_edge_at(&self, _receiver: usize, edge: ControlEdge, out: &L) -> L {
        self.join_edge(edge, out)
    }
}

mod sealed {
    pub trait Sealed {}
}

/// The direction a fold runs in, as a type: `Forward` flows each output to the instructions it
/// reaches, `Backward` to the instructions that reach it.
pub trait Direction: sealed::Sealed {
    /// The state each node starts with at the fixpoint of `analysis` over `cfg`, by node.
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

/// The fixpoint of `analysis` over `cfg` in direction `D`: each node's input state.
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
    let count = cfg.count();
    let edges = if BACKWARD {
        Csr::backward(cfg, count + 1)
    } else {
        Csr::forward(cfg, count + 1, |kind| kind)
    };
    let mut flow = Flow::<L, A> {
        analysis,
        edges,
        lattice: PhantomData,
    };
    let nodes = flow.blocks();
    let states = (0..nodes).map(|pc| flow.analysis.seed(pc)).collect();
    let work = dataflow::Pending::all(nodes);
    dataflow::solve_ordered::<_, BACKWARD, L>(&mut flow, states, work, |state| Some(state))
}

/// The driver's view of a fold: a node's state is the join of the outputs its edges carried in.
struct Flow<'a, L, A> {
    analysis: &'a mut A,
    /// The edges the driver reads: for each node, the nodes its output flows to, with the edge kind.
    edges: Csr<ControlEdge>,
    lattice: PhantomData<L>,
}

impl<L: Lattice, A: Analysis<L>> Dataflow for Flow<'_, L, A> {
    type State = L;

    fn blocks(&self) -> usize {
        self.edges.nodes()
    }

    fn edges(&self, block: usize) -> &[usize] {
        self.edges.of(block)
    }

    fn entry_state(&self, block: usize) -> Option<L> {
        Some(self.analysis.seed(block))
    }

    fn join(&self, into: &mut L, incoming: &L) -> bool {
        let joined = into.clone().join(incoming.clone());
        dataflow::set_joined(into, joined)
    }

    fn transfer(&mut self, block: usize, state: &L) -> L {
        self.analysis.transfer(block, state)
    }

    fn transfer_edge_at(&self, block: usize, index: usize, out: &L) -> L {
        let kind = self.edges.kind(block, index);
        self.analysis.join_edge_at(self.edges.of(block)[index], kind, out)
    }
}
