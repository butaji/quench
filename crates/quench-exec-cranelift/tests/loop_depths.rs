//! The same loop on the base depth alone and on base plus the Cranelift depth must leave the
//! same registers, and the hot blocks must have been promoted to Cranelift code.

use quench_exec::frame::{Frame, HEADER_WORDS};
use quench_exec::{BlockId, Executor, Ladder, Next, Word};
use quench_exec_cranelift::toy::{BODY, EXIT, HEAD, LOOP_BLOCKS, STEP};
use quench_exec_cranelift::{CraneliftDepth, RustBase, ToyLoop};

/// The loop runs while r0 < LIMIT.
const LIMIT: Word = 10;
/// Registers the loop reads: r0 counter, r1 limit, r2 accumulator, r3 step.
const REGISTERS: usize = 4;
const COUNTER: usize = 0;
const ACCUMULATOR: usize = 2;
const STEP_REG: usize = 3;
/// Blocks that run more than once, so the ledger weighs them.
const HOT: [BlockId; 3] = [HEAD, BODY, STEP];

fn initial_frame() -> Vec<Word> {
    let mut words = vec![0; HEADER_WORDS + REGISTERS];
    words[HEADER_WORDS + 1] = LIMIT;
    words[HEADER_WORDS + STEP_REG] = 1;
    words
}

/// Runs the loop from block 0 on `ladder`; returns the executor and the final frame.
fn run_loop(ladder: Ladder<ToyLoop>) -> (Box<Executor<ToyLoop>>, Vec<Word>) {
    let executor = Executor::new(ToyLoop, LOOP_BLOCKS, ladder);
    let mut words = initial_frame();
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

#[test]
fn base_depth_sums_the_loop() {
    let (_executor, words) = run_loop(base_ladder());
    assert_eq!(register(&words, COUNTER), LIMIT);
    assert_eq!(register(&words, ACCUMULATOR), LIMIT * (LIMIT - 1) / 2);
}

#[test]
fn cranelift_depth_matches_the_base_depth() {
    let (_base, base_words) = run_loop(base_ladder());
    let (_cranelift, cranelift_words) = run_loop(cranelift_ladder());
    assert_eq!(cranelift_words, base_words);
}

#[test]
fn hot_blocks_are_promoted_to_cranelift_code() {
    let (executor, _words) = run_loop(cranelift_ladder());
    let memo = executor.memo();
    for block in HOT {
        let base = memo.base(block).expect("a run block is materialized");
        assert_ne!(
            memo.cell(block).code.get() as usize,
            base as usize,
            "block {block:?} stayed base"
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
    let (executor, _words) = run_loop(cranelift_ladder());
    let memo = executor.memo();
    assert_eq!(
        memo.current(EXIT).0,
        0,
        "the exit runs once and is not weighed"
    );
}
