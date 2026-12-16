//! Depth 0: each block is a Rust function that interprets its description on the frame.

use quench_core::kernel::{Base, BlockId, Built, Code, Cost, Exit, Frame, Next, Run, Word};

use crate::toy::{End, LOOP_BLOCKS, ToyBlock, ToyBlocks, ToyLoop};

/// Ir the base spends building one block (it is interpreted, so nothing to build).
const BASE_BUILD_IR: u64 = 0;
/// Ir one base run of a block costs.
const BASE_RUN_IR: u64 = 100;
/// Bytes the base keeps resident per block.
const BASE_BYTES: u64 = 0;

/// The base code of every toy block, indexed by block id.
const BASE_CODE: [Code; LOOP_BLOCKS as usize] = [
    base_block::<0>,
    base_block::<1>,
    base_block::<2>,
    base_block::<3>,
];

/// The base depth of [`ToyLoop`].
#[derive(Clone, Copy, Debug, Default)]
pub struct RustBase;

impl Base<ToyLoop> for RustBase {
    fn build(&self, _program: &ToyLoop, block: BlockId) -> Built {
        let cost = Cost {
            build: BASE_BUILD_IR,
            per_run: BASE_RUN_IR,
            bytes: BASE_BYTES,
        };
        Built {
            code: BASE_CODE[block.0 as usize],
            deps: Vec::new(),
            cost,
            tail: None,
        }
    }
}

/// The base code of block `B`.
///
/// # Safety
/// Called only through the `Code` contract: `frame` is live and holds the block's registers.
unsafe extern "C" fn base_block<const B: u32>(
    frame: *mut Word,
    _run: *const Run,
    _at: Next,
) -> Exit {
    let block = ToyLoop.block(BlockId(B));
    // SAFETY: `frame` is live and holds the registers the block names (the `Code` contract).
    let next = unsafe { interpret(&block, Frame::from_raw(frame)) };
    Exit { frame, next }
}

/// Runs a block's additions and returns where it continues.
///
/// # Safety
/// The frame holds every register the block names.
unsafe fn interpret(block: &ToyBlock, frame: Frame) -> Next {
    for add in block.adds {
        // SAFETY: per the contract.
        unsafe {
            let sum = frame
                .get(add.a as usize)
                .wrapping_add(frame.get(add.b as usize));
            frame.set(add.dst as usize, sum);
        }
    }
    match block.end {
        End::Goto(next) => Next::enter(next),
        End::Less {
            a,
            b,
            then,
            otherwise,
        } => {
            // SAFETY: per the contract.
            let less = unsafe { frame.get(a as usize) < frame.get(b as usize) };
            Next::enter(if less { then } else { otherwise })
        }
        End::Halt => Next::HOST,
    }
}
