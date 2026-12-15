//! Regions: control flow over combinators, the one region type of every tier (a JIT's loop or body region, a closed
//! program's functions under AOT). A region is a graph of blocks, each a combinator, with branch and join edges; a
//! `Program` is the regions of a closed world, so a projection takes a whole program and the facts per program point.

use quench_edge::SiteId;

use crate::row::RowTable;
use crate::{Combinator, Ir, Effects};

/// A block of a region: its index in `Region::blocks`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(pub u32);

/// A function of a program: its index in `Program::regions` (`quench_edge::FunctionId`).
pub use quench_edge::FunctionId;

/// How control leaves a block.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Edge {
    /// Falls or jumps to one block (a join where several edges reach it).
    Goto(BlockId),
    /// Takes `taken` where the block's last row decided true, else `other`.
    Branch { taken: BlockId, other: BlockId },
    /// One of `targets` by the block's selector, `default` otherwise.
    Switch {
        targets: Vec<BlockId>,
        default: BlockId,
    },
    /// Leaves the region with its result.
    Return,
    /// Leaves to the interpreter at this point (a miss): the one exit every projection shares.
    Exit,
}

/// A control-flow graph of combinators: `blocks[i]` runs, then `edges[i]` picks what runs next. Block 0 is the entry.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Region {
    pub blocks: Vec<Combinator>,
    pub edges: Vec<Edge>,
}

impl Region {
    /// A region of one straight-line block.
    pub fn straight(body: Combinator) -> Self {
        Region {
            blocks: vec![body],
            edges: vec![Edge::Return],
        }
    }

    /// Adds a block and the edge that leaves it; returns its id.
    pub fn push(&mut self, block: Combinator, edge: Edge) -> BlockId {
        self.blocks.push(block);
        self.edges.push(edge);
        BlockId((self.blocks.len() - 1) as u32)
    }

    /// The blocks control reaches from `block`.
    pub fn successors(&self, block: BlockId) -> Vec<BlockId> {
        match &self.edges[block.0 as usize] {
            Edge::Goto(to) => vec![*to],
            Edge::Branch { taken, other } => vec![*taken, *other],
            Edge::Switch { targets, default } => {
                targets.iter().copied().chain([*default]).collect()
            }
            Edge::Return | Edge::Exit => Vec::new(),
        }
    }

    /// The effects of the region: the union of its blocks', plus control and any exit an edge takes.
    pub fn effects(&self, table: &impl RowTable) -> Effects {
        let mut effects = Effects::PURE;
        for (block, edge) in self.blocks.iter().zip(&self.edges) {
            effects = effects | block.effects(table);
            effects = effects
                | match edge {
                    Edge::Exit => Effects::MAY_EXIT,
                    Edge::Goto(_) | Edge::Return => Effects::PURE,
                    Edge::Branch { .. } | Edge::Switch { .. } => Effects::CONTROL,
                };
        }
        effects
    }

    /// The cost of running every block once (a static bound for picking among plans; a profile weights it).
    pub fn cost(&self, table: &impl RowTable) -> Ir {
        self.blocks
            .iter()
            .fold(Ir::ZERO, |sum, block| sum + block.cost(table))
    }
}

/// A closed program: one region per function, `entry` the one it starts in.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Program {
    pub regions: Vec<Region>,
    pub entry: FunctionId,
}

impl Program {
    pub fn region(&self, function: FunctionId) -> &Region {
        &self.regions[function.index()]
    }
}

/// A program point: a block of a function's region. Facts are per point (`projection::Facts::holds_at`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Point {
    pub function: FunctionId,
    pub block: BlockId,
}

/// An instruction of a function: where a site's facts are about and the exact point a frame resumes at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Instr {
    pub function: FunctionId,
    pub pc: SiteId,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Ir, RowRef};

    struct Table;
    impl RowTable for Table {
        fn cost(&self, row: RowRef) -> Ir {
            Ir::measured(u64::from(row.op))
        }
        fn effects(&self, _: RowRef) -> Effects {
            Effects::PURE
        }
        fn guard_cost(&self, _: u32) -> Ir {
            Ir::ZERO
        }
    }

    #[test]
    fn a_loop_region() {
        let leaf = |op| Combinator::leaf(RowRef::new(op, 0));
        let mut region = Region {
            blocks: Vec::new(),
            edges: Vec::new(),
        };
        let head = region.push(
            leaf(1),
            Edge::Branch {
                taken: BlockId(1),
                other: BlockId(2),
            },
        );
        let body = region.push(
            Combinator::seq(leaf(2), Combinator::call(FunctionId::from_raw(1))),
            Edge::Goto(head),
        );
        let exit = region.push(Combinator::id(), Edge::Return);
        assert_eq!(region.successors(head), vec![body, exit]);
        assert_eq!(region.cost(&Table), Ir::measured(3));
        assert!(region.effects(&Table).contains(Effects::CONTROL));
        let program = Program {
            regions: vec![region, Region::straight(leaf(4))],
            entry: FunctionId::from_raw(0),
        };
        assert_eq!(program.region(FunctionId::from_raw(1)).blocks.len(), 1);
    }
}
