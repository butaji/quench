//! Integration tests for the executor on a toy program.
//!
//! Registers are i64 words in a frame. Blocks:
//! - `LOOP`: `r0 += 1`; continue at `LOOP` while `r0 < r1`, else go to `DONE`.
//! - `DONE`: return to the caller.
//! - `CALL` / `DOUBLE` / `AFTER`: push a callee, double `r0` in it, copy `r0` to `r1` after it.
//! - `COUNT` / `COUNT_RESUME`: a recursion that counts its depth into `r1`.
//! - `TAIL`: a block whose deeper code recovers into the base code at `RECOVER_PC`.
//!
//! Base code is `base_entry::<B>`, deeper code is `deep_entry::<B>`; both are plain
//! `unsafe extern "C" fn` items. Counters are thread-local, and libtest runs each test on its
//! own thread, so tests do not see each other's counts.

use std::cell::RefCell;

use quench_core::kernel::abi::{Code, Exit, Next, Word};
use quench_core::kernel::frame::{Frame, HEADER_WORDS};
use quench_core::kernel::{Base, BlockId, Built, Cost, Depth, Dep, Executor, Ladder, Run};

const LOOP: u32 = 0;
const DONE: u32 = 1;
const CALL: u32 = 2;
const DOUBLE: u32 = 3;
const AFTER: u32 = 4;
const COUNT: u32 = 5;
const COUNT_RESUME: u32 = 6;
const TAIL: u32 = 7;
const BLOCK_COUNT: usize = 8;

/// Registers per toy frame: `r0` is the value, `r1` the limit or the result.
const REGS: usize = 2;
const R0: usize = 0;
const R1: usize = 1;
const FRAME_WORDS: usize = HEADER_WORDS + REGS;
/// Words for a stack that holds a few toy frames.
const SMALL_STACK: usize = FRAME_WORDS * 4;

/// The fact that the deeper code depends on; retiring it sends blocks back to base.
const RETIRE_FACT: u32 = 7;
const BASE_PER_RUN: u64 = 100;
const DEEP_PER_RUN: u64 = 10;
const DEEP_BUILD: u64 = 10;
const DEEP_BYTES: u64 = 8;
const BASE_COST: Cost = Cost { build: 0, per_run: BASE_PER_RUN, bytes: 0 };

const STEP: Word = 1;
const ENTRY_PC: u32 = 0;
/// The point in `TAIL` where deeper code recovers into base code.
const RECOVER_PC: u32 = 3;
const TAIL_SCALE: Word = 10;
const DOUBLE_FACTOR: Word = 2;
const CALL_INPUT: Word = 5;

const LAZY_LOOP_LIMIT: Word = 3;
/// Enough LOOP runs to pass the first weighings and promote LOOP.
const PROMOTE_LIMIT: Word = 1000;
const RETIRE_BATCH: Word = 500;
const TAIL_RUNS: Word = 10;
const RECURSION_DEPTH: Word = 100_000;

/// The toy program: its blocks are fixed, so it carries no data.
struct Toy;

/// Counters that tests read to see which code ran.
#[derive(Default)]
struct Counts {
    base_builds: [u32; BLOCK_COUNT],
    base_runs: [u64; BLOCK_COUNT],
    deep_runs: [u64; BLOCK_COUNT],
    deep_builds: u32,
    recovered: u64,
}

thread_local! {
    static COUNTS: RefCell<Counts> = RefCell::new(Counts::default());
}

fn tally<T>(f: impl FnOnce(&mut Counts) -> T) -> T {
    COUNTS.with_borrow_mut(f)
}

fn counts<T>(f: impl FnOnce(&Counts) -> T) -> T {
    COUNTS.with_borrow(f)
}

fn reset() {
    COUNTS.with_borrow_mut(|c| *c = Counts::default());
}

/// A toy frame, addressed through its registers.
#[derive(Clone, Copy)]
struct Regs(*mut Word);

impl Regs {
    /// # Safety
    /// `frame` is a live toy frame with `REGS` registers.
    unsafe fn at(frame: *mut Word) -> Self {
        Self(frame)
    }

    fn get(self, index: usize) -> Word {
        // SAFETY: a `Regs` only ever wraps a toy frame, which has `REGS` registers.
        unsafe { Frame::from_raw(self.0).get(index) }
    }

    fn set(self, index: usize, value: Word) {
        // SAFETY: a `Regs` only ever wraps a toy frame, which has `REGS` registers.
        unsafe { Frame::from_raw(self.0).set(index, value) }
    }

    /// Pushes a callee toy frame that returns to `resume`.
    fn push(self, resume: u32) -> Regs {
        // SAFETY: the test stack has room for every frame the program pushes (see `run_in`).
        let callee = unsafe { Frame::from_raw(self.0).push(REGS, Next::enter(BlockId(resume))) };
        Regs(callee.raw())
    }

    /// Returns to the caller, where this frame's header says to continue.
    fn pop(self) -> Exit {
        // SAFETY: every toy frame's header was written by `push` or `Frame::outermost`.
        let (caller, next) = unsafe { Frame::from_raw(self.0).pop() };
        Exit { frame: caller.raw(), next }
    }

    /// Continues in `block` on this frame.
    fn enter(self, block: u32) -> Exit {
        Exit { frame: self.0, next: Next::enter(BlockId(block)) }
    }

    /// The frame this frame's last call pushed: it sits right after this frame's registers.
    fn callee(self) -> Regs {
        // SAFETY: this frame made a call that returned, so its callee lies in the stack.
        Regs(unsafe { self.0.add(FRAME_WORDS) })
    }
}

/// Writes an outermost header and the two registers of a host frame on `stack`.
fn host_frame(stack: &mut [Word], r0: Word, r1: Word) -> Regs {
    assert!(stack.len() >= FRAME_WORDS, "stack too small for the host frame");
    // SAFETY: the assertion above gives room for the header and the registers.
    let frame = unsafe { Frame::outermost(stack.as_mut_ptr()) };
    let regs = Regs(frame.raw());
    regs.set(R0, r0);
    regs.set(R1, r1);
    regs
}

/// Runs `block` on a host frame in a stack of `words` words; returns the registers afterwards.
fn run_in(exec: &Executor<Toy>, words: usize, block: u32, r0: Word, r1: Word) -> (Word, Word) {
    let mut stack = vec![0; words];
    let regs = host_frame(&mut stack, r0, r1);
    // SAFETY: `regs` heads `stack`, which has room for every frame `block` pushes.
    unsafe { exec.run(regs.0, Next::enter(BlockId(block))) };
    (regs.get(R0), regs.get(R1))
}

fn loop_body(regs: Regs) -> Exit {
    let next = regs.get(R0) + STEP;
    regs.set(R0, next);
    if next < regs.get(R1) { regs.enter(LOOP) } else { regs.enter(DONE) }
}

fn call_body(regs: Regs) -> Exit {
    let callee = regs.push(AFTER);
    callee.set(R0, regs.get(R0));
    callee.enter(DOUBLE)
}

fn double_body(regs: Regs) -> Exit {
    regs.set(R0, regs.get(R0) * DOUBLE_FACTOR);
    regs.pop()
}

fn after_body(regs: Regs) -> Exit {
    regs.set(R1, regs.callee().get(R0));
    regs.pop()
}

fn count_body(regs: Regs) -> Exit {
    if regs.get(R0) == 0 {
        regs.set(R1, 0);
        return regs.pop();
    }
    let callee = regs.push(COUNT_RESUME);
    callee.set(R0, regs.get(R0) - STEP);
    callee.enter(COUNT)
}

fn count_resume_body(regs: Regs) -> Exit {
    regs.set(R1, regs.callee().get(R1) + STEP);
    regs.pop()
}

/// Base `TAIL`: at entry it adds one to `r0`; at the recovery point it only finishes.
fn tail_base(regs: Regs, at: Next) -> Exit {
    if at.pc() == ENTRY_PC {
        regs.set(R0, regs.get(R0) + STEP);
    } else {
        tally(|c| c.recovered += 1);
    }
    regs.set(R1, regs.get(R0) * TAIL_SCALE);
    regs.pop()
}

/// Deeper `TAIL`: does the entry work, then leaves into base code at `RECOVER_PC`.
fn tail_deep(regs: Regs) -> Exit {
    regs.set(R0, regs.get(R0) + STEP);
    Exit { frame: regs.0, next: Next::at(BlockId(TAIL), RECOVER_PC) }
}

fn base_dispatch(block: u32, regs: Regs, at: Next) -> Exit {
    match block {
        LOOP => loop_body(regs),
        DONE => regs.pop(),
        CALL => call_body(regs),
        DOUBLE => double_body(regs),
        AFTER => after_body(regs),
        COUNT => count_body(regs),
        COUNT_RESUME => count_resume_body(regs),
        TAIL => tail_base(regs, at),
        _ => unreachable!("no toy block {block}"),
    }
}

fn deep_dispatch(block: u32, regs: Regs, at: Next) -> Exit {
    match block {
        TAIL => tail_deep(regs),
        _ => base_dispatch(block, regs, at),
    }
}

/// The base code of block `BLOCK`.
unsafe extern "C" fn base_entry<const BLOCK: u32>(frame: *mut Word, _run: *const Run, at: Next) -> Exit {
    tally(|c| c.base_runs[BLOCK as usize] += 1);
    // SAFETY: the executor calls every code with a live toy frame.
    base_dispatch(BLOCK, unsafe { Regs::at(frame) }, at)
}

/// The deeper code of block `BLOCK`: the same work as the base code, counted separately.
unsafe extern "C" fn deep_entry<const BLOCK: u32>(frame: *mut Word, _run: *const Run, at: Next) -> Exit {
    tally(|c| c.deep_runs[BLOCK as usize] += 1);
    // SAFETY: the executor calls every code with a live toy frame.
    deep_dispatch(BLOCK, unsafe { Regs::at(frame) }, at)
}

fn base_code(block: BlockId) -> Code {
    match block.0 {
        LOOP => base_entry::<LOOP>,
        DONE => base_entry::<DONE>,
        CALL => base_entry::<CALL>,
        DOUBLE => base_entry::<DOUBLE>,
        AFTER => base_entry::<AFTER>,
        COUNT => base_entry::<COUNT>,
        COUNT_RESUME => base_entry::<COUNT_RESUME>,
        TAIL => base_entry::<TAIL>,
        other => unreachable!("no toy block {other}"),
    }
}

fn deep_code(block: BlockId) -> Code {
    match block.0 {
        LOOP => deep_entry::<LOOP>,
        DONE => deep_entry::<DONE>,
        CALL => deep_entry::<CALL>,
        DOUBLE => deep_entry::<DOUBLE>,
        AFTER => deep_entry::<AFTER>,
        COUNT => deep_entry::<COUNT>,
        COUNT_RESUME => deep_entry::<COUNT_RESUME>,
        TAIL => deep_entry::<TAIL>,
        other => unreachable!("no toy block {other}"),
    }
}

/// Depth 0: builds every block when it first runs.
struct ToyBase;

impl Base<Toy> for ToyBase {
    fn build(&self, _program: &Toy, block: BlockId) -> Built {
        tally(|c| c.base_builds[block.0 as usize] += 1);
        Built { code: base_code(block), deps: Vec::new(), cost: BASE_COST, tail: None }
    }
}

/// A deeper depth with a given per-run cost, depending on `RETIRE_FACT`.
struct Specialized {
    per_run: u64,
}

impl Depth<Toy> for Specialized {
    fn estimate(&self, _program: &Toy, _block: BlockId) -> Option<Cost> {
        Some(self.deep_cost())
    }

    fn build(&self, _program: &Toy, block: BlockId) -> Option<Built> {
        tally(|c| c.deep_builds += 1);
        Some(Built { code: deep_code(block), deps: vec![Dep(RETIRE_FACT)], cost: self.deep_cost(), tail: None })
    }
}

impl Specialized {
    fn deep_cost(&self) -> Cost {
        Cost { build: DEEP_BUILD, per_run: self.per_run, bytes: DEEP_BYTES }
    }
}

fn specialized(per_run: u64) -> Box<dyn Depth<Toy>> {
    Box::new(Specialized { per_run })
}

fn fast_ladder() -> Vec<Box<dyn Depth<Toy>>> {
    vec![specialized(DEEP_PER_RUN)]
}

fn executor(deeper: Vec<Box<dyn Depth<Toy>>>) -> Box<Executor<Toy>> {
    let blocks = u32::try_from(BLOCK_COUNT).expect("toy block count fits in u32");
    Executor::new(Toy, blocks, Ladder { base: Box::new(ToyBase), deeper })
}

#[test]
fn lazy_materialization_builds_only_blocks_that_run() {
    reset();
    let exec = executor(fast_ladder());
    run_in(&exec, SMALL_STACK, LOOP, 0, LAZY_LOOP_LIMIT);
    let builds = counts(|c| c.base_builds);
    assert_eq!(builds[LOOP as usize], 1, "LOOP is built once, however often it runs");
    assert_eq!(builds[DONE as usize], 1, "DONE is built once when it runs");
    assert!(builds[CALL as usize..].iter().all(|&n| n == 0), "blocks that never ran are not built");
}

#[test]
fn promotion_follows_the_per_run_saving() {
    reset();
    let exec = executor(fast_ladder());
    let (r0, _) = run_in(&exec, SMALL_STACK, LOOP, 0, PROMOTE_LIMIT);
    assert_eq!(r0, PROMOTE_LIMIT);
    assert!(counts(|c| c.deep_runs[LOOP as usize]) > 0, "LOOP is promoted after enough runs");

    reset();
    let flat = executor(vec![specialized(BASE_PER_RUN)]);
    run_in(&flat, SMALL_STACK, LOOP, 0, PROMOTE_LIMIT);
    assert_eq!(counts(|c| c.deep_builds), 0, "an equal per-run cost is never built");
    assert_eq!(counts(|c| c.deep_runs[LOOP as usize]), 0);
    assert_eq!(counts(|c| c.base_runs[LOOP as usize]), PROMOTE_LIMIT);
}

#[test]
fn retire_returns_dependents_to_base_then_they_deepen_again() {
    reset();
    let exec = executor(fast_ladder());
    run_in(&exec, SMALL_STACK, LOOP, 0, PROMOTE_LIMIT);
    let deep_promoted = counts(|c| c.deep_runs[LOOP as usize]);
    assert!(deep_promoted > 0, "LOOP is promoted before the retire");

    exec.memo().retire(Dep(RETIRE_FACT));
    let base_before = counts(|c| c.base_runs[LOOP as usize]);
    run_in(&exec, SMALL_STACK, LOOP, 0, RETIRE_BATCH);
    assert_eq!(counts(|c| c.deep_runs[LOOP as usize]), deep_promoted, "retired LOOP runs its base code");
    assert_eq!(counts(|c| c.base_runs[LOOP as usize]) - base_before, RETIRE_BATCH);

    run_in(&exec, SMALL_STACK, LOOP, 0, PROMOTE_LIMIT);
    assert!(counts(|c| c.deep_runs[LOOP as usize]) > deep_promoted, "LOOP deepens again");
}

#[test]
fn recovery_resumes_base_at_the_recovery_point() {
    reset();
    let exec = executor(fast_ladder());
    let mut stack = vec![0; SMALL_STACK];
    let regs = host_frame(&mut stack, 0, 0);
    for _ in 0..TAIL_RUNS {
        // SAFETY: `regs` heads `stack`, which has room for the toy frame.
        unsafe { exec.run(regs.0, Next::enter(BlockId(TAIL))) };
    }
    assert_eq!(regs.get(R0), TAIL_RUNS, "every run adds one to r0");
    assert_eq!(regs.get(R1), TAIL_RUNS * TAIL_SCALE, "base code at the recovery point finishes");
    let (deep, recovered) = counts(|c| (c.deep_runs[TAIL as usize], c.recovered));
    assert!(deep > 0, "TAIL ran its deeper code");
    assert_eq!(recovered, deep, "each deeper run recovered into base code once");
}

#[test]
fn call_and_return_through_frame_stack() {
    reset();
    let exec = executor(fast_ladder());
    let (r0, r1) = run_in(&exec, SMALL_STACK, CALL, CALL_INPUT, 0);
    assert_eq!(r0, CALL_INPUT, "the callee's doubling does not touch the caller's registers");
    assert_eq!(r1, CALL_INPUT * DOUBLE_FACTOR, "the caller read the callee's result after the call");
    assert_eq!(counts(|c| c.base_runs[DOUBLE as usize]), 1);
    assert_eq!(counts(|c| c.base_runs[AFTER as usize]), 1);
}

#[test]
fn deep_recursion_runs_on_the_trampoline() {
    reset();
    let exec = executor(fast_ladder());
    let depth = usize::try_from(RECURSION_DEPTH).expect("depth fits in usize");
    let (_, r1) = run_in(&exec, FRAME_WORDS * (depth + 1), COUNT, RECURSION_DEPTH, 0);
    assert_eq!(r1, RECURSION_DEPTH, "the recursion returned its depth");
    assert!(counts(|c| c.deep_runs[COUNT as usize]) > 0, "the recursion was promoted");
}
