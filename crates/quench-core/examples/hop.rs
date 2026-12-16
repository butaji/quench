//! Prices one transition of the executor. Usage: `hop N [plain|call|recover]`.
//!
//! Plain: A (r0 += 1) enters B; B enters A while r0 < N, else pops to the host. Two hops per
//! iteration. Call: A pushes a callee frame, the callee C pops back to B. Recover: A returns
//! `Next::at(A, 1)` once per iteration, so the trampoline recovers into A's base code.
//! The final register is printed so the work cannot be folded away.

use quench_core::kernel::{Base, BlockId, Built, Code, Cost, Exit, Executor, Frame, Ladder, Next, Run, Word};

const BLOCK_A: BlockId = BlockId(0);
const BLOCK_B: BlockId = BlockId(1);
const BLOCK_C: BlockId = BlockId(2);
const BLOCKS: u32 = 3;
const R_COUNT: usize = 0;
const R_LIMIT: usize = 1;
const REGISTERS: usize = 2;
const FRAME_WORDS: usize = 64;
const ZERO_COST: Cost = Cost { build: 0, per_run: 0, bytes: 0 };

#[derive(Clone, Copy, Debug)]
enum Mode {
    Plain,
    Call,
    Recover,
}

impl Mode {
    fn parse(arg: Option<&str>) -> Self {
        match arg {
            Some("call") => Self::Call,
            Some("recover") => Self::Recover,
            _ => Self::Plain,
        }
    }

    fn block_a(self) -> Code {
        match self {
            Self::Plain => block_a_plain,
            Self::Call => block_a_call,
            Self::Recover => block_a_recover,
        }
    }
}

/// Depth 0 for this toy program: every block has its one code for the mode.
struct Toy {
    mode: Mode,
}

impl Base<()> for Toy {
    fn build(&self, _program: &(), block: BlockId) -> Built {
        let code: Code = match block {
            BLOCK_A => self.mode.block_a(),
            BLOCK_B => block_b,
            _ => block_c,
        };
        Built { code, deps: Vec::new(), cost: ZERO_COST, tail: None }
    }
}

/// Adds one to the counter register.
///
/// # Safety
/// `frame` is a live frame with the counter register.
unsafe fn bump(frame: *mut Word) {
    // SAFETY: per the contract.
    unsafe {
        let f = Frame::from_raw(frame);
        f.set(R_COUNT, f.get(R_COUNT) + 1);
    }
}

/// # Safety
/// The executor's calling convention: `frame` and `run` are live for the call.
unsafe extern "C" fn block_a_plain(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    // SAFETY: per the contract.
    unsafe { bump(frame) };
    Exit { frame, next: Next::enter(BLOCK_B) }
}

/// # Safety
/// The executor's calling convention: `frame` and `run` are live for the call.
unsafe extern "C" fn block_a_call(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    // SAFETY: per the contract; the stack has room for the callee header.
    unsafe {
        bump(frame);
        let callee = Frame::from_raw(frame).push(REGISTERS, Next::enter(BLOCK_B));
        Exit { frame: callee.raw(), next: Next::enter(BLOCK_C) }
    }
}

/// # Safety
/// The executor's calling convention: `frame` and `run` are live for the call.
unsafe extern "C" fn block_a_recover(frame: *mut Word, _run: *const Run, at: Next) -> Exit {
    if at.is_recovery() {
        // SAFETY: per the contract.
        unsafe { bump(frame) };
        return Exit { frame, next: Next::enter(BLOCK_B) };
    }
    Exit { frame, next: Next::at(BLOCK_A, 1) }
}

/// # Safety
/// The executor's calling convention: `frame` and `run` are live for the call.
unsafe extern "C" fn block_c(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    // SAFETY: the callee header was written by `push`.
    let (caller, next) = unsafe { Frame::from_raw(frame).pop() };
    Exit { frame: caller.raw(), next }
}

/// # Safety
/// The executor's calling convention: `frame` and `run` are live for the call.
unsafe extern "C" fn block_b(frame: *mut Word, _run: *const Run, _at: Next) -> Exit {
    // SAFETY: the frame holds the counter and limit registers.
    let (count, limit) = unsafe {
        let f = Frame::from_raw(frame);
        (f.get(R_COUNT), f.get(R_LIMIT))
    };
    if count < limit {
        return Exit { frame, next: Next::enter(BLOCK_A) };
    }
    // SAFETY: the outermost header returns to the host.
    let (caller, next) = unsafe { Frame::from_raw(frame).pop() };
    Exit { frame: caller.raw(), next }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let n: u64 = args.get(1).map_or(0, |s| s.parse().expect("N must be an unsigned integer"));
    let mode = Mode::parse(args.get(2).map(String::as_str));
    let ladder = Ladder { base: Box::new(Toy { mode }), deeper: Vec::new() };
    let executor = Executor::new((), BLOCKS, ladder);
    let mut words = vec![0 as Word; FRAME_WORDS];
    // SAFETY: `words` has room for the header and the two registers used.
    let frame = unsafe { Frame::outermost(words.as_mut_ptr()) };
    // SAFETY: the frame holds at least two registers.
    unsafe { frame.set(R_LIMIT, n) };
    // SAFETY: the frame and its stack live in `words` for the whole run.
    unsafe { executor.run(frame.raw(), Next::enter(BLOCK_A)) };
    // SAFETY: the frame holds at least one register.
    let count = unsafe { frame.get(R_COUNT) };
    println!("mode={mode:?} n={n} r0={count}");
}
