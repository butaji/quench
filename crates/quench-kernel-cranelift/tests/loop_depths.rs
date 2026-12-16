//! The same loop on the base depth alone and on base plus the Cranelift depth must leave the
//! same registers and the same run counts, and the hot blocks must have been promoted to native
//! code that chains through tail entries.

use quench_core::kernel::frame::{Frame, HEADER_WORDS};
use quench_core::kernel::cells::EntryCell;
use quench_core::kernel::{BlockId, Executor, Ladder, Next, Word};
use quench_kernel_cranelift::toy::{BODY, EXIT, HEAD, LOOP_BLOCKS, STEP};
use quench_kernel_cranelift::{CraneliftDepth, RustBase, ToyLoop};

/// Limits the loop runs to: `r0` counts up to it.
const SMALL_LIMIT: Word = 10;
const MEDIUM_LIMIT: Word = 1000;
const LARGE_LIMIT: Word = 100_000;
/// Long enough that a non-tail chain of native blocks would overflow the stack.
const HUGE_LIMIT: Word = 1_000_000;
/// Registers the loop reads: r0 counter, r1 limit, r2 accumulator, r3 step.
const REGISTERS: usize = 4;
const COUNTER: usize = 0;
const ACCUMULATOR: usize = 2;
const STEP_REG: usize = 3;
/// Blocks that run more than once, so the ledger weighs them.
const HOT: [BlockId; 3] = [HEAD, BODY, STEP];

fn initial_frame(limit: Word) -> Vec<Word> {
    let mut words = vec![0; HEADER_WORDS + REGISTERS];
    words[HEADER_WORDS + 1] = limit;
    words[HEADER_WORDS + STEP_REG] = 1;
    words
}

/// Runs the loop from block 0 to `limit` on `ladder`; returns the executor and the final frame.
fn run_loop(ladder: Ladder<ToyLoop>, limit: Word) -> (Box<Executor<ToyLoop>>, Vec<Word>) {
    let executor = Executor::new(ToyLoop, LOOP_BLOCKS, ladder);
    let mut words = initial_frame(limit);
    // SAFETY: `words` holds the header and every register the loop names; the loop pushes no
    // callee frame, so no access leaves the buffer.
    unsafe {
        let frame = Frame::outermost(words.as_mut_ptr());
        executor.run(frame.raw(), Next::enter(BlockId(0)));
    }
    (executor, words)
}

fn base_ladder() -> Ladder<ToyLoop> {
    Ladder {
        base: Box::new(RustBase),
        deeper: Vec::new(),
    }
}

fn cranelift_ladder() -> Ladder<ToyLoop> {
    Ladder {
        base: Box::new(RustBase),
        deeper: vec![Box::new(CraneliftDepth::new())],
    }
}

fn register(words: &[Word], index: usize) -> Word {
    words[HEADER_WORDS + index]
}

fn runs_of(cells: &[&EntryCell]) -> Vec<u64> {
    cells.iter().map(|cell| cell.runs.get()).collect()
}

fn block_cells(executor: &Executor<ToyLoop>) -> Vec<&EntryCell> {
    (0..LOOP_BLOCKS)
        .map(|b| executor.memo().cell(BlockId(b)))
        .collect()
}

#[test]
fn base_depth_sums_the_loop() {
    let (_executor, words) = run_loop(base_ladder(), SMALL_LIMIT);
    assert_eq!(register(&words, COUNTER), SMALL_LIMIT);
    assert_eq!(
        register(&words, ACCUMULATOR),
        SMALL_LIMIT * (SMALL_LIMIT - 1) / 2
    );
}

#[test]
fn cranelift_depth_matches_the_base_depth() {
    for limit in [SMALL_LIMIT, MEDIUM_LIMIT, LARGE_LIMIT] {
        let (_base, base_words) = run_loop(base_ladder(), limit);
        let (_cranelift, cranelift_words) = run_loop(cranelift_ladder(), limit);
        assert_eq!(cranelift_words, base_words, "limit {limit}");
    }
}

#[test]
fn a_long_native_run_finishes_without_growing_the_stack() {
    let (_executor, words) = run_loop(cranelift_ladder(), HUGE_LIMIT);
    assert_eq!(register(&words, COUNTER), HUGE_LIMIT);
    assert_eq!(
        register(&words, ACCUMULATOR),
        HUGE_LIMIT * (HUGE_LIMIT - 1) / 2
    );
}

#[test]
fn every_cell_counts_the_same_runs_as_the_base_depth() {
    for limit in [SMALL_LIMIT, MEDIUM_LIMIT] {
        let (base, _) = run_loop(base_ladder(), limit);
        let (cranelift, _) = run_loop(cranelift_ladder(), limit);
        assert_eq!(
            runs_of(&block_cells(&cranelift)),
            runs_of(&block_cells(&base)),
            "limit {limit}"
        );
    }
}

#[test]
fn hot_blocks_are_promoted_to_cranelift_code() {
    let (executor, _words) = run_loop(cranelift_ladder(), SMALL_LIMIT);
    let memo = executor.memo();
    for block in HOT {
        let base = memo.base(block).expect("a run block is materialized");
        assert_ne!(
            memo.cell(block).code.get() as usize,
            base as usize,
            "block {block:?} stayed base"
        );
        assert!(
            !memo.cell(block).tail.get().is_null(),
            "block {block:?} has a tail entry"
        );
        assert_eq!(
            memo.current(block).0,
            1,
            "block {block:?} is not at depth 1"
        );
    }
}

#[test]
fn cold_exit_stays_on_the_base_depth() {
    let (executor, _words) = run_loop(cranelift_ladder(), SMALL_LIMIT);
    let memo = executor.memo();
    assert_eq!(
        memo.current(EXIT).0,
        0,
        "the exit runs once and is not weighed"
    );
    assert!(
        memo.cell(EXIT).tail.get().is_null(),
        "base code has no tail entry"
    );
}
