//! Delimited one-shot continuations on the executor: a generator, exception-style abort,
//! nested prompts, resume under another parent, and segment reuse. The generator's blocks
//! live in `common`; the blocks here are toy codes (`unsafe extern "C"`) that use it.

mod common;

use std::cell::{Cell, RefCell};

use quench_kernel::abi::{Code, Exit, Next, Word};
use quench_kernel::cont::PROMPT_REGISTERS;
use quench_kernel::{BlockId, Executor, Frame, Run, capture, delimit, resume, undelimit};

use common::{Program, HOST_REGISTERS, HOST_WORDS};

const ABORT_START: BlockId = BlockId(16);
const ABORT_BODY: BlockId = BlockId(17);
const DESCEND: BlockId = BlockId(18);
const ABORT: BlockId = BlockId(19);
const AFTER_ABORT: BlockId = BlockId(20);
const NEST_START: BlockId = BlockId(24);
const NEST_BODY: BlockId = BlockId(25);
const NEST_INNER: BlockId = BlockId(26);
const NEST_CAPTURE: BlockId = BlockId(27);
const NEST_CAPTURED: BlockId = BlockId(28);
const NEST_C1_AFTER: BlockId = BlockId(29);
const NEST_INNER_RET: BlockId = BlockId(30);
const NEST_OUTER_AFTER: BlockId = BlockId(31);
const NEST_FINISHED: BlockId = BlockId(32);

const ABORT_TAG: Word = 2;
const NEST_OUTER_TAG: Word = 2;
const NEST_INNER_TAG: Word = 1;
const OUTER_VALUE: Word = 77;
const ERROR_VALUE: Word = 0xE;
/// Depth of the third call below the prompt: the frames are depth 1, 2 and 3.
const ABORT_DEPTH: Word = 3;
const FIRST_DEPTH: Word = 1;
const STEP: Word = 1;
/// The one register of a callee frame: its depth.
const DEPTH: usize = 0;
const CALLEE_REGISTERS: usize = PROMPT_REGISTERS;
/// Host register that receives the abort's error value.
const R1: usize = 1;
const R0: usize = 0;

const GENERATOR_TOTAL: Word = 1000;
const POOL_RUNS: usize = 10_000;
const POOL_TOTAL: Word = 3;
const PAUSE_AT: Word = 1;
const RESUME_TOTAL: Word = 2;
/// Host stacks of the resume test: the second parent sits past the first host frame.
const SECOND_STACK_WORDS: usize = HOST_WORDS * 2;

thread_local! {
    static TRACE: RefCell<Vec<BlockId>> = const { RefCell::new(Vec::new()) };
    static DISCARD_OUTER: Cell<bool> = const { Cell::new(false) };
}

fn visit(block: BlockId) {
    TRACE.with_borrow_mut(|t| t.push(block));
}

fn trace() -> Vec<BlockId> {
    TRACE.with_borrow(|t| t.clone())
}

fn triangle(n: Word) -> Word {
    n * (n + STEP) / 2
}

fn test_code(block: BlockId) -> Option<Code> {
    match block {
        ABORT_START => Some(abort_start),
        ABORT_BODY => Some(abort_body),
        DESCEND => Some(descend),
        ABORT => Some(abort),
        AFTER_ABORT => Some(after_abort),
        NEST_START => Some(nest_start),
        NEST_BODY => Some(nest_body),
        NEST_INNER => Some(nest_inner),
        NEST_CAPTURE => Some(nest_capture),
        NEST_CAPTURED => Some(nest_captured),
        NEST_C1_AFTER => Some(nest_c1_after),
        NEST_INNER_RET => Some(nest_inner_ret),
        NEST_OUTER_AFTER => Some(nest_outer_after),
        NEST_FINISHED => Some(nest_finished),
        _ => None,
    }
}

/// Runs `block` on the host frame `frame` until the executor leaves for the host.
///
/// # Safety
/// `frame` is a host frame whose stack has room for every frame the block pushes on the
/// current segment (the generator's prompts take their own segments).
unsafe fn enter(exec: &Executor<Program>, frame: Frame, block: BlockId) {
    // SAFETY: per the contract.
    unsafe { exec.run(frame.raw(), Next::enter(block)) };
}

unsafe extern "C" fn abort_start(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    let segment = common::with_stacks(|s| s.take());
    // SAFETY: `frame` is the live host frame; the segment is fresh from the pool.
    unsafe { delimit(Frame::from_raw(frame), Next::enter(AFTER_ABORT), ABORT_TAG, Next::enter(ABORT_BODY), segment) }
}

unsafe extern "C" fn abort_body(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    // SAFETY: the body runs on its prompt frame, which has room for a callee after its register.
    let callee = unsafe { Frame::from_raw(frame).push(CALLEE_REGISTERS, Next::enter(DESCEND)) };
    // SAFETY: the callee has its depth register.
    unsafe { callee.set(DEPTH, FIRST_DEPTH) };
    Exit { frame: callee.raw(), next: Next::enter(DESCEND) }
}

unsafe extern "C" fn descend(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    // SAFETY: a descent frame has its depth register.
    let here = unsafe { Frame::from_raw(frame) };
    let depth = unsafe { here.get(DEPTH) };
    if depth == ABORT_DEPTH {
        return Exit { frame, next: Next::enter(ABORT) };
    }
    // SAFETY: the stack has room for the next callee after this frame's register.
    let callee = unsafe { here.push(CALLEE_REGISTERS, Next::enter(DESCEND)) };
    // SAFETY: the callee has its depth register.
    unsafe { callee.set(DEPTH, depth + STEP) };
    Exit { frame: callee.raw(), next: Next::enter(DESCEND) }
}

unsafe extern "C" fn abort(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    // SAFETY: ABORT runs three calls below the prompt of ABORT_TAG, which encloses it.
    let (cont, caller, at) = unsafe { capture(Frame::from_raw(frame), Next::enter(ABORT), ABORT_TAG) };
    common::with_stacks(|s| s.give(cont.discard()));
    // SAFETY: the caller is the host frame, which has HOST_REGISTERS registers.
    unsafe { caller.set(R1, ERROR_VALUE) };
    Exit { frame: caller.raw(), next: at }
}

unsafe extern "C" fn after_abort(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    Exit { frame, next: Next::HOST }
}

unsafe extern "C" fn nest_start(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    visit(NEST_START);
    let segment = common::with_stacks(|s| s.take());
    // SAFETY: `frame` is the live host frame; the outer prompt takes a fresh segment.
    unsafe {
        delimit(Frame::from_raw(frame), Next::enter(NEST_CAPTURED), NEST_OUTER_TAG, Next::enter(NEST_BODY), segment)
    }
}

unsafe extern "C" fn nest_body(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    visit(NEST_BODY);
    let segment = common::with_stacks(|s| s.take());
    // SAFETY: the outer prompt is live; the inner prompt takes a fresh segment under it.
    unsafe {
        delimit(
            Frame::from_raw(frame),
            Next::enter(NEST_OUTER_AFTER),
            NEST_INNER_TAG,
            Next::enter(NEST_INNER),
            segment,
        )
    }
}

unsafe extern "C" fn nest_inner(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    visit(NEST_INNER);
    // SAFETY: the inner prompt's segment has room for a callee after its register.
    let callee = unsafe { Frame::from_raw(frame).push(CALLEE_REGISTERS, Next::enter(NEST_INNER_RET)) };
    Exit { frame: callee.raw(), next: Next::enter(NEST_CAPTURE) }
}

unsafe extern "C" fn nest_capture(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    visit(NEST_CAPTURE);
    // SAFETY: the callee lies inside the inner prompt, which is inside the outer prompt
    // (tag NEST_OUTER_TAG), so the capture walks past the inner prompt.
    let (cont, caller, at) = unsafe { capture(Frame::from_raw(frame), Next::enter(NEST_C1_AFTER), NEST_OUTER_TAG) };
    common::park(cont);
    Exit { frame: caller.raw(), next: at }
}

unsafe extern "C" fn nest_captured(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    visit(NEST_CAPTURED);
    let cont = common::take_parked().expect("the capture parked its continuation");
    if DISCARD_OUTER.get() {
        common::with_stacks(|s| s.give(cont.discard()));
        return Exit { frame, next: Next::HOST };
    }
    // SAFETY: the host frame is live; the outer prompt now returns into NEST_FINISHED.
    unsafe { resume(cont, Frame::from_raw(frame), Next::enter(NEST_FINISHED)) }
}

unsafe extern "C" fn nest_c1_after(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    visit(NEST_C1_AFTER);
    // SAFETY: the callee was pushed by the inner body, so its header names the inner prompt.
    let (parent, at) = unsafe { Frame::from_raw(frame).pop() };
    Exit { frame: parent.raw(), next: at }
}

unsafe extern "C" fn nest_inner_ret(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    visit(NEST_INNER_RET);
    // SAFETY: the inner body finished; its prompt's segment goes back to the pool.
    let prompt = unsafe { Frame::from_raw(frame) };
    common::with_stacks(|s| unsafe { undelimit(prompt, s) })
}

unsafe extern "C" fn nest_outer_after(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    visit(NEST_OUTER_AFTER);
    // SAFETY: the outer body finished; its prompt's segment goes back to the pool.
    let prompt = unsafe { Frame::from_raw(frame) };
    common::with_stacks(|s| unsafe { undelimit(prompt, s) })
}

unsafe extern "C" fn nest_finished(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    visit(NEST_FINISHED);
    Exit { frame, next: Next::HOST }
}

#[test]
fn generator_yields_each_value_once_and_finishes() {
    let exec = common::executor(common::no_extra);
    let mut stack = vec![0; HOST_WORDS];
    let host = common::host_frame(&mut stack);
    common::configure(GENERATOR_TOTAL, None);
    // SAFETY: the host frame heads `stack`; the generator's prompt takes its own segment.
    unsafe { enter(&exec, host, common::START) };
    assert_eq!(common::yields(), GENERATOR_TOTAL, "one yield per value");
    assert_eq!(common::sum(), triangle(GENERATOR_TOTAL), "each value reached SUM once");
    assert_eq!(common::last_sum_frame(), Some(host), "the finish returned to the host");
    assert_eq!(common::pool_len(), 1, "the finished body gave its segment back");
}

#[test]
fn abort_three_calls_deep_continues_at_the_prompt_caller() {
    let exec = common::executor(test_code);
    let mut stack = vec![0; HOST_WORDS];
    let host = common::host_frame(&mut stack);
    // SAFETY: the host frame has room for its registers; the abort's frames take a segment.
    unsafe {
        host.set(R0, OUTER_VALUE);
        enter(&exec, host, ABORT_START);
    }
    // SAFETY: the host frame is live and has HOST_REGISTERS registers.
    let (outer, error) = unsafe { (host.get(R0), host.get(R1)) };
    assert_eq!(outer, OUTER_VALUE, "the outer frame's registers are intact");
    assert_eq!(error, ERROR_VALUE, "the prompt's caller received the error value");
    assert_eq!(common::pool_len(), 1, "the aborted segment went back to the pool");
}

#[test]
fn capturing_an_outer_prompt_from_inside_an_inner_one_resumes_and_finishes() {
    TRACE.with_borrow_mut(Vec::clear);
    let exec = common::executor(test_code);
    let mut stack = vec![0; HOST_WORDS];
    let host = common::host_frame(&mut stack);
    // SAFETY: the host frame heads `stack`; both prompts take their own segments.
    unsafe { enter(&exec, host, NEST_START) };
    assert_eq!(
        trace(),
        [
            NEST_START,
            NEST_BODY,
            NEST_INNER,
            NEST_CAPTURE,
            NEST_CAPTURED,
            NEST_C1_AFTER,
            NEST_INNER_RET,
            NEST_OUTER_AFTER,
            NEST_FINISHED,
        ],
        "the capture takes both prompts, and the resumed run unwinds through both"
    );
    assert_eq!(common::pool_len(), 2, "both segments went back to the pool");
}

/// LIMITATION: `Cont` owns exactly one segment. Capturing the outer prompt from inside the
/// inner one also detaches the inner prompt's frames, but only the outer segment is owned by
/// the `Cont`. Discarding it returns one segment to the pool, and the inner segment is leaked.
#[test]
fn discarding_an_outer_capture_leaks_the_inner_segment() {
    TRACE.with_borrow_mut(Vec::clear);
    DISCARD_OUTER.set(true);
    let exec = common::executor(test_code);
    let mut stack = vec![0; HOST_WORDS];
    let host = common::host_frame(&mut stack);
    // SAFETY: as in the nested test; the discarded continuation never runs again.
    unsafe { enter(&exec, host, NEST_START) };
    DISCARD_OUTER.set(false);
    assert_eq!(trace().last(), Some(&NEST_CAPTURED), "the capture was discarded, not resumed");
    assert_eq!(common::pool_len(), 1, "LIMITATION: only the outer segment returns; the inner one leaks");
}

#[test]
fn resume_under_another_parent_returns_into_the_new_parent() {
    let exec = common::executor(common::no_extra);
    let mut first_stack = vec![0; HOST_WORDS];
    let parent_a = common::host_frame(&mut first_stack);
    let mut second_stack = vec![0; SECOND_STACK_WORDS];
    let root = common::host_frame(&mut second_stack);
    // SAFETY: the second stack has room for a callee header and its registers past the root.
    let parent_b = unsafe { root.push(HOST_REGISTERS, Next::HOST) };

    common::configure(RESUME_TOTAL, Some(PAUSE_AT));
    // SAFETY: parent_a heads its stack; the generator's prompt takes its own segment.
    unsafe { enter(&exec, parent_a, common::START) };
    assert_eq!(common::sum(), PAUSE_AT, "the first yield reached SUM on parent_a, which parked");
    assert_eq!(common::last_sum_frame(), Some(parent_a));

    // SAFETY: parent_b is a live frame at another stack position; the parked continuation resumes under it.
    unsafe { enter(&exec, parent_b, common::RESUME) };
    assert_eq!(common::yields(), RESUME_TOTAL, "both yields happened");
    assert_eq!(common::sum(), triangle(RESUME_TOTAL), "every value reached SUM once");
    assert_eq!(common::last_sum_frame(), Some(parent_b), "the finish returned into the new parent");
    assert_eq!(common::pool_len(), 1, "the finished body gave its segment back");
}

#[test]
fn segments_are_reused_across_generator_runs() {
    let exec = common::executor(common::no_extra);
    let mut stack = vec![0; HOST_WORDS];
    let host = common::host_frame(&mut stack);
    common::configure(POOL_TOTAL, None);
    for run in 0..POOL_RUNS {
        // SAFETY: the host frame heads `stack`; each run's prompt takes and returns a segment.
        unsafe { enter(&exec, host, common::START) };
        assert_eq!(common::sum(), triangle(POOL_TOTAL), "run {run} sums its values");
        if run > 0 {
            assert_eq!(common::pool_at_start(), 1, "run {run} took the segment the previous run returned");
        }
    }
    assert_eq!(common::pool_len(), 1, "one segment served every run");
}
