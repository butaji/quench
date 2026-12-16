//! The executor. It owns a program, its ladder of depths and its memo, and runs blocks with a
//! trampoline: load the cell, call the code, continue at the exit. Native code that knows its
//! successor jumps through the same cell itself; the trampoline is the same step written once
//! in Rust.

use crate::kernel::abi::{BlockId, Code, Exit, Next, Word};
use crate::kernel::print::Ladder;
use crate::kernel::cost::Decision;
use crate::kernel::cells::Cells;

/// Byte offset of [`Run::cells`]: native code loads the entry table's base from here.
pub const CELLS_OFFSET: usize = core::mem::offset_of!(Run, cells);

/// What every code receives besides its frame: the entry table, and the way back into the
/// executor for the cold steps (materializing a block).
#[repr(C)]
pub struct Run {
    pub cells: *const crate::kernel::cells::EntryCell,
    executor: *const (),
    materialize: unsafe fn(*const (), BlockId) -> Code,
}

/// One program's executor.
pub struct Executor<P> {
    program: P,
    ladder: Ladder<P>,
    memo: Cells,
    run: Run,
}

impl<P> Executor<P> {
    /// An executor whose blocks all start cold.
    pub fn new(program: P, blocks: u32, ladder: Ladder<P>) -> Box<Self> {
        let memo = Cells::new(blocks, materialize_thunk);
        let run = Run { cells: memo.cells(), executor: core::ptr::null(), materialize: materialize_erased::<P> };
        let mut executor = Box::new(Self { program, ladder, memo, run });
        executor.run.executor = (&raw const *executor).cast();
        executor
    }

    pub fn memo(&self) -> &Cells {
        &self.memo
    }

    pub fn program(&self) -> &P {
        &self.program
    }

    /// Runs from `next` on `frame` until a code exits to the host; returns the last frame.
    ///
    /// # Safety
    /// `frame` is a frame per [`crate::kernel::frame`] with room for every frame the run pushes.
    pub unsafe fn run(&self, frame: *mut Word, next: Next) -> *mut Word {
        let mut exit = Exit { frame, next };
        while !exit.next.is_host() {
            // SAFETY: per the contract; every code keeps the frame invariant.
            exit = unsafe { self.step(exit) };
        }
        exit.frame
    }

    /// One transition: the only place a block is entered from Rust.
    #[inline(always)]
    unsafe fn step(&self, exit: Exit) -> Exit {
        let block = exit.next.block();
        let code = if exit.next.is_recovery() {
            // SAFETY: a recovery names a block that a code of this program left.
            unsafe { self.memo.recover(block) }
        } else {
            // SAFETY: every `Next` a code returns names a block of this program.
            let cell = unsafe { self.memo.cell_unchecked(block) };
            if cell.enter() {
                self.weigh(block);
            }
            cell.code.get()
        };
        // SAFETY: the caller's contract covers the frame; `self.run` lives as long as `self`.
        unsafe { code(exit.frame, &self.run, exit.next) }
    }

    /// The block reached its weighing: maybe build the next depth.
    fn weigh(&self, block: BlockId) {
        let runs = self.memo.cell(block).runs.get();
        let recoveries = self.memo.take_recoveries(block);
        let (depth, now) = self.memo.current(block);
        let deeper = self.ladder.after(depth);
        let next = deeper.and_then(|d| d.estimate(&self.program, block));
        let decision = self.memo.with_ledger(block, |l| l.weigh(runs, &now, next.as_ref(), recoveries));
        if decision != Decision::Deepen {
            return;
        }
        match deeper.and_then(|d| d.build(&self.program, block)) {
            Some(built) => self.memo.install(block, depth + 1, built),
            None => drop(self.memo.with_ledger(block, |l| l.weigh(runs, &now, None, recoveries))),
        }
    }

    fn materialize(&self, block: BlockId) -> Code {
        let built = self.ladder.base.build(&self.program, block);
        let code = built.code;
        self.memo.install_base(block, built);
        code
    }
}

unsafe fn materialize_erased<P>(executor: *const (), block: BlockId) -> Code {
    // SAFETY: `Run::executor` always points at the `Executor<P>` that built this `Run`.
    unsafe { &*executor.cast::<Executor<P>>() }.materialize(block)
}

/// The code every cold cell starts with: build the base, then run it in place.
unsafe extern "C" fn materialize_thunk(frame: *mut Word, run: *const Run, at: Next) -> Exit {
    // SAFETY: `run` is the executor's run context.
    unsafe {
        let code = ((*run).materialize)((*run).executor, at.block());
        code(frame, run, at)
    }
}
