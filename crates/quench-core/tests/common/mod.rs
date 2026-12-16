//! The toy generator, shared by the continuation tests and the yield example (which includes
//! this file by path, so each run prices the same code the tests check).
//!
//! `START` delimits prompt `TAG` on a pooled segment, with `SUM` as the parent's continuation.
//! The prompt frame is the body's frame. `BODY` yields `1..=total`: each yield writes its value
//! into the prompt's [`MAILBOX`], captures the prompt and returns to the caller, which lands in
//! `SUM`. `SUM` adds the mailbox and resumes the parked continuation, or stops (keeping it
//! parked) when `pause_at` asks it to. When the body has nothing left it returns through
//! `undelimit`, and `SUM` finds no parked continuation and exits to the host.

#![allow(dead_code)] // The example and the tests each use a different subset.

use std::cell::RefCell;

use quench_core::kernel::abi::{Code, Exit, Next, Word};
use quench_core::kernel::cont::MAILBOX;
use quench_core::kernel::frame::HEADER_WORDS;
use quench_core::kernel::{
    Base, BlockId, Built, Cont, Cost, Executor, Frame, Ladder, Run, Stacks, capture, delimit, resume, undelimit,
};

/// The generator's prompt tag.
pub const TAG: Word = 1;
pub const START: BlockId = BlockId(0);
pub const BODY: BlockId = BlockId(1);
pub const SUM: BlockId = BlockId(2);
pub const RESUME: BlockId = BlockId(3);
/// Entry-table size shared by every program in these tests.
pub const BLOCKS: u32 = 64;
/// Registers of a host frame.
pub const HOST_REGISTERS: usize = 2;
/// Words a host frame occupies: its header and its registers.
pub const HOST_WORDS: usize = HEADER_WORDS + HOST_REGISTERS;

const FIRST_VALUE: Word = 1;
const STEP: Word = 1;
const ZERO_COST: Cost = Cost { build: 0, per_run: 0, bytes: 0 };

/// Everything the generator's codes share: the segment pool, the parked continuation, and
/// what the last yield left behind.
#[derive(Default)]
struct Generator {
    stacks: Stacks,
    parked: Option<Cont>,
    prompt: Option<Frame>,
    total: Word,
    pause_at: Option<Word>,
    next_value: Word,
    yields: Word,
    sum: Word,
    last_sum_frame: Option<Frame>,
    pool_at_start: usize,
}

thread_local! {
    static GEN: RefCell<Generator> = RefCell::new(Generator::default());
}

fn with_generator<T>(f: impl FnOnce(&mut Generator) -> T) -> T {
    GEN.with_borrow_mut(f)
}

/// Sets the next run's yield count and, optionally, the yield at which `SUM` parks instead
/// of resuming.
pub fn configure(total: Word, pause_at: Option<Word>) {
    with_generator(|g| {
        g.total = total;
        g.pause_at = pause_at;
    });
}

pub fn sum() -> Word {
    with_generator(|g| g.sum)
}

pub fn yields() -> Word {
    with_generator(|g| g.yields)
}

/// The frame `SUM` last ran on: the parent that received the last yield or the finish.
pub fn last_sum_frame() -> Option<Frame> {
    with_generator(|g| g.last_sum_frame)
}

/// Segments in the pool when `START` last ran (before it took one).
pub fn pool_at_start() -> usize {
    with_generator(|g| g.pool_at_start)
}

pub fn pool_len() -> usize {
    with_stacks(|s| s.len())
}

pub fn with_stacks<T>(f: impl FnOnce(&mut Stacks) -> T) -> T {
    with_generator(|g| f(&mut g.stacks))
}

pub fn park(cont: Cont) {
    with_generator(|g| g.parked = Some(cont));
}

pub fn take_parked() -> Option<Cont> {
    with_generator(|g| g.parked.take())
}

/// The outermost frame on `stack`, with room for [`HOST_REGISTERS`] registers.
pub fn host_frame(stack: &mut [Word]) -> Frame {
    assert!(stack.len() >= HOST_WORDS, "stack too small for a host frame");
    // SAFETY: the assertion gives the outermost header and its registers room on `stack`.
    unsafe { Frame::outermost(stack.as_mut_ptr()) }
}

unsafe extern "C" fn start_code(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    let segment = with_generator(|g| {
        g.pool_at_start = g.stacks.len();
        g.next_value = FIRST_VALUE;
        g.yields = 0;
        g.sum = 0;
        g.stacks.take()
    });
    // SAFETY: `frame` is the live frame START runs on; the segment is fresh from the pool.
    unsafe { delimit(Frame::from_raw(frame), Next::enter(SUM), TAG, Next::enter(BODY), segment) }
}

unsafe extern "C" fn body_code(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    // SAFETY: the body runs on its prompt frame, which is live.
    let prompt = unsafe { Frame::from_raw(frame) };
    let value = with_generator(|g| {
        if g.next_value > g.total {
            return None;
        }
        let value = g.next_value;
        g.next_value += STEP;
        Some(value)
    });
    let Some(value) = value else {
        // SAFETY: the body is finished; its prompt's segment goes back to the pool.
        return with_stacks(|s| unsafe { undelimit(prompt, s) });
    };
    // SAFETY: the prompt frame has room for its one mailbox register.
    unsafe { prompt.set(MAILBOX, value) };
    // SAFETY: the prompt frame delimits TAG and encloses itself.
    let (cont, caller, at) = unsafe { capture(prompt, Next::enter(BODY), TAG) };
    with_generator(|g| {
        g.parked = Some(cont);
        g.prompt = Some(prompt);
    });
    Exit { frame: caller.raw(), next: at }
}

/// Adds the pending yield to the sum. `None` when nothing is parked (the body finished);
/// otherwise whether the generator should continue now.
fn take_yield(parent: Frame) -> Option<bool> {
    with_generator(|g| {
        g.last_sum_frame = Some(parent);
        g.parked.as_ref()?;
        let prompt = g.prompt?;
        // SAFETY: a parked continuation's prompt frame stays alive until it is resumed or discarded.
        g.sum += unsafe { prompt.get(MAILBOX) };
        g.yields += STEP;
        Some(g.pause_at != Some(g.yields))
    })
}

unsafe extern "C" fn sum_code(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    // SAFETY: the executor runs SUM on a live frame.
    let parent = unsafe { Frame::from_raw(frame) };
    match take_yield(parent) {
        Some(true) => {
            let cont = take_parked().expect("a yield parks its continuation");
            // SAFETY: the parent is live; the parked continuation resumes under it.
            unsafe { resume(cont, parent, Next::enter(SUM)) }
        }
        _ => Exit { frame, next: Next::HOST },
    }
}

unsafe extern "C" fn resume_code(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    let cont = take_parked().expect("RESUME needs a parked generator");
    // SAFETY: the frame is live; the parked continuation's segment is owned by the Cont.
    unsafe { resume(cont, Frame::from_raw(frame), Next::enter(SUM)) }
}

/// The code of the generator's blocks.
pub fn generator_code(block: BlockId) -> Option<Code> {
    match block {
        START => Some(start_code),
        BODY => Some(body_code),
        SUM => Some(sum_code),
        RESUME => Some(resume_code),
        _ => None,
    }
}

/// Depth 0 of a program: the program's own blocks first, then the generator's.
pub struct Program {
    extra: fn(BlockId) -> Option<Code>,
}

struct Blocks;

impl Base<Program> for Blocks {
    fn build(&self, program: &Program, block: BlockId) -> Built {
        let code = (program.extra)(block)
            .or_else(|| generator_code(block))
            .expect("every block of the program has code");
        Built { code, deps: Vec::new(), cost: ZERO_COST, tail: None }
    }
}

/// An executor for the generator plus the blocks `extra` provides.
pub fn executor(extra: fn(BlockId) -> Option<Code>) -> Box<Executor<Program>> {
    Executor::new(Program { extra }, BLOCKS, Ladder { base: Box::new(Blocks), deeper: Vec::new() })
}

/// A program with no blocks of its own.
pub fn no_extra(_block: BlockId) -> Option<Code> {
    None
}
