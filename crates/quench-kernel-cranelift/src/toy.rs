//! A toy program: blocks of register additions ending in a branch, a jump or a halt. The base
//! depth interprets this description and the Cranelift depth compiles it; both mean the same.

use quench_core::kernel::BlockId;

/// Number of blocks in [`ToyLoop`].
pub const LOOP_BLOCKS: u32 = 4;
/// The loop head: `r[0] < r[1]` decides the body or the exit.
pub const HEAD: BlockId = BlockId(0);
/// The loop body: `r[2] += r[0]`.
pub const BODY: BlockId = BlockId(1);
/// The loop exit: halts the run.
pub const EXIT: BlockId = BlockId(2);
/// The step: `r[0] += r[3]`, then back to the head.
pub const STEP: BlockId = BlockId(3);

/// `r[dst] = r[a] + r[b]` on wrapping words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Add {
    pub dst: u8,
    pub a: u8,
    pub b: u8,
}

/// How a block ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// Continue at a block.
    Goto(BlockId),
    /// Continue at `then` when `r[a] < r[b]` (unsigned), else at `otherwise`.
    Less {
        a: u8,
        b: u8,
        then: BlockId,
        otherwise: BlockId,
    },
    /// The run is over.
    Halt,
}

/// One block: its additions in order, then how it ends.
#[derive(Clone, Copy, Debug)]
pub struct ToyBlock {
    pub adds: &'static [Add],
    pub end: End,
}

/// A program as its blocks.
pub trait ToyBlocks {
    fn block(&self, id: BlockId) -> ToyBlock;
}

/// `while r[0] < r[1] { r[2] += r[0]; r[0] += r[3] }` with `r[3] == 1`.
#[derive(Clone, Copy, Debug)]
pub struct ToyLoop;

impl ToyBlocks for ToyLoop {
    fn block(&self, id: BlockId) -> ToyBlock {
        match id {
            HEAD => ToyBlock {
                adds: &[],
                end: End::Less {
                    a: 0,
                    b: 1,
                    then: BODY,
                    otherwise: EXIT,
                },
            },
            BODY => ToyBlock {
                adds: &[Add { dst: 2, a: 2, b: 0 }],
                end: End::Goto(STEP),
            },
            EXIT => ToyBlock {
                adds: &[],
                end: End::Halt,
            },
            STEP => ToyBlock {
                adds: &[Add { dst: 0, a: 0, b: 3 }],
                end: End::Goto(HEAD),
            },
            BlockId(other) => panic!("ToyLoop has no block {other}"),
        }
    }
}
