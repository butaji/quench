//! Control transfers and selections of a closed function: the branches, jumps and returns its blocks end with,
//! the choice of a value by a test or an index, and the dispatch over a sealed class set. The rules are
//! `quench_runtime::staged::closed_numbers` and `staged::emitted_words`, re-exported as they are; only the cold
//! block is the builder's own.
use super::*;

use quench_emit::Builder;

pub use quench_runtime::staged::closed_numbers::{
    branch, branch_below, branch_on_answer, branch_on_nullish, branch_with, chosen, dispatch, jump, nonzero_or, ret,
};
pub use quench_runtime::staged::emitted_words::unreachable;

/// A new block for a rare path (a miss, a growth, a status exit), marked cold: its code is laid out after the hot code.
pub fn cold_block(builder: &mut Builder<'_>) -> ir::Block {
    let block = builder.create_block();
    builder.set_cold_block(block);
    block
}
