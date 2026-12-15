//! The lane activation a direct call admits, pushes, runs and pops (`direct_frame.rs`): the cell's
//! room and the plain depth bound, the callee's native frame and context words, the body's entry,
//! the pop, and how the call ended (`CallOutcome`).

use crate::stage::StencilStage;
use super::*;
use crate::layout::JS_STEP_ACTIVATION_LIMIT;
use crate::staged::call::NativeStack;
use crate::staged::call_outcome::{CallOutcome, Word};

/// Admits the call's window in the lane's room: `admit_native` over the values past the stack's top,
/// the activations past the count (the plain depth included), with
/// the callee's recovery space (`recovery`) reserved and its own frame needed. Returns the window's top, room and fill.
#[inline(always)]
pub(super) fn admit_window(
    stage: &mut Concrete,
    record: usize,
    cell: usize,
    recovery: usize,
    payload: usize,
    tops: protocol::LaneTops<u64>,
) -> Option<(u64, u64, u64)> {
    let top = word_at(tops.values_at as usize, 0);
    let end = word_at(payload, JS_STEP_LANE_VALUES_END);
    let depth = word_at(tops.plain_at as usize, PLAIN_DEPTH_AT);
    let records = word_at(word_at(payload, JS_STEP_ACTIVATION_COUNT) as usize, 0);
    let limit = word_at(word_at(payload, JS_STEP_ACTIVATION_LIMIT) as usize, 0);
    let stack = NativeStack {
        values: end.saturating_sub(top) >> WORD_SHIFT,
        activations: limit.saturating_sub(records + depth),
        reserved: word_at(recovery, RECOVERY_VALUES_AT) + FRAME_CONTEXT_WORDS as u64,
        need_activations: word_at(recovery, RECOVERY_ACTIVATIONS_AT) + 1,
    };
    let (room, fill) = admit_native(stage, cell as u64, stack, ())?;
    Some((top, room, fill))
}

/// Whether the push keeps the plain depth and frames within the limit. The payload names the limit's
/// cell (`LaneStack::plain_depth_limit`), which Rust zeroes when it changes the frames under a bound
/// run or the run's window is a leaf's (`refuse_direct_calls_in_leaf`): the helper row calls then.
/// Comparing against the cell's address instead admitted every call, so a body entered as a leaf
/// pushed its callee over the leaf's pending activation (crypto's and deltablue's `--b-jit` failures).
#[inline(always)]
pub(super) fn within_plain_depth(payload: usize, depth: u64, frames: u64) -> bool {
    depth + frames <= word_at(word_at(payload, PLAIN_DEPTH_LIMIT) as usize, 0)
}

impl<const ARGC: usize, const MODE: u8, const CHECKED: bool, const PLACED: bool>
    Direct<ARGC, MODE, CHECKED, PLACED>
{
    /// Pops the frame the call pushed: the plain depth, innermost window and body top it found, and the values' top.
    /// Where Rust observed the frame, the activation pops where Rust keeps it (`LaneStack::pop_observed_header`), as the
    /// u-jit's `pop_native` pops it: a nested entry to emitted code under the callee (`Vm::stack_words_in_lane`) made its
    /// native header a record (`LaneStack::spill_plain`), leaving no plain header, or a helper linked it
    /// (`native_frames::link_header`), which cleared its NATIVE flag and gave it a side record that pops with it.
    #[inline(always)]
    pub(super) fn pop(a: &DirectAdmission) {
        let mut stage = StencilStage::from_hole(0);
        protocol::pop_native_frame(
            &mut stage,
            &a.tops,
            a.top as u64,
            a.frames,
            word_at(a.payload, JS_STEP_INVALIDATION_TABLE),
            Some((a.depth, a.registers)),
            #[inline(always)]
            |_| {
                core::hint::cold_path();
                // SAFETY: the payload's helper is `pop_observed_header_in_lane`, which takes the VM and residual words.
                unsafe {
                    let helper: unsafe extern "C" fn(u64, u64) -> u64 =
                        transmute(word_at(a.payload, JS_STEP_POP_OBSERVED_HEADER) as usize);
                    helper(
                        word_at(a.payload, JS_STEP_VM),
                        word_at(a.payload, JS_STEP_RESIDUAL),
                    );
                }
            },
        );
    }

    /// The row entry a direct call enters: the callee's proven-arguments entry where every Number guard it skips (the cell's
    /// `numbers`) is one the call's proven arguments (`CallRecord::proven_args`) cover, else its row entry; 0 where it has none.
    #[inline(always)]
    fn row_entry(&self, cell: usize) -> usize {
        let proven = word_at(cell, CELL_PROVEN_AT) as usize;
        let covered =
            word_at(cell, CELL_NUMBERS_AT) & !self.field(offset_of!(CallRecord, proven_args)) == 0;
        if covered && proven != 0 {
            proven
        } else {
            word_at(cell, CELL_ROWS_AT) as usize
        }
    }

    /// Runs the pushed callee: its row entry (the row ABI) where it has one, else its lane body entry.
    #[inline(always)]
    pub(super) fn run_body(&self, s: &S, a: &DirectAdmission, this: u64, captures: u64) -> BodyReturn {
        let rows = self.row_entry(a.cell);
        let ctx = s.ctx;
        // SAFETY: the cell's entries are the callee's published body, entered with the window `admit` proved.
        unsafe {
            if rows != 0 {
                let entry: RowsEntry = transmute(rows);
                let RowsReturn { value, status } = entry(a.top, ctx, this, captures);
                BodyReturn {
                    status: status as u32,
                    value,
                }
            } else {
                let entry: BodyEntry = transmute(word_at(a.cell, CELL_ENTRY_AT) as usize);
                entry(ctx, this, captures, a.top)
            }
        }
    }

    /// The callee's context words in its window: its receiver where its activation reads `this`, its captures,
    /// its environment and its capture pointer.
    #[inline(always)]
    pub(super) fn write_context(&self, a: &DirectAdmission, this: u64, captures: u64) {
        // The receiver only where the callee's activation reads `this`: the cell's word says so, read now, so a
        // republish that changes it is seen by the next call.
        if word_at(a.cell, CELL_USES_THIS_AT) != 0 {
            set_context_word(a.top, CONTEXT_THIS, this);
        }
        set_context_word(a.top, CONTEXT_BODY, captures);
        // The callee's environment and captures pointer, which the interpreter reads from a linked frame.
        set_context_word(a.top, CONTEXT_ENV, self.field(offset_of!(CallRecord, env)));
        set_context_word(
            a.top,
            CONTEXT_CAPTURE,
            self.field(offset_of!(CallRecord, capture)),
        );
    }

    /// The header the callee's native frame records: the call, the caller's register file and base, the packed
    /// instruction and the callee.
    #[inline(always)]
    pub(super) fn body_header(&self, s: &S) -> protocol::BodyHeader<u64> {
        protocol::BodyHeader {
            call: self.field(offset_of!(CallRecord, call)),
            caller_registers: s.frame as u64,
            caller_base: self.field(offset_of!(CallRecord, caller_base)),
            packed: self.field(offset_of!(CallRecord, packed)),
            callee: self.field(offset_of!(CallRecord, callee)),
        }
    }

    /// Pushes the callee's native frame: its body and descriptor at the frame's index (the descriptor links the native
    /// header where Rust observes it, `native_frames::link_header`), the plain depth and window it bumps: the native
    /// frame every tier pushes.
    #[inline(always)]
    pub(super) fn enter_native_frame(&self, a: &DirectAdmission, header: protocol::BodyHeader<u64>) {
        let mut stage = StencilStage::from_hole(0);
        protocol::push_native_frame(
            &mut stage,
            &a.tops,
            protocol::NativeFrame {
                window: a.top as u64,
                header,
                body: word_at(a.cell, CELL_BODY_AT),
                invalidation: word_at(a.cell, CELL_INVALIDATION_AT),
                descriptor: self.field(offset_of!(CallRecord, descriptor)),
                index: a.frames,
                next: (a.top + ((a.room + FRAME_CONTEXT_WORDS) << WORD_SHIFT)) as u64,
            },
            // The tables load here, past the window's fill, so their addresses are not live across it.
            #[inline(always)]
            |_| protocol::NativePlaces {
                bodies: word_at(a.payload, JS_STEP_BODY_TABLE),
                invalidations: word_at(a.payload, JS_STEP_INVALIDATION_TABLE),
                descriptors: word_at(a.payload, JS_STEP_NATIVE_TABLE),
                plain_at: a.tops.plain_at,
                depth: a.depth,
            },
        );
    }

    /// Whether the caller of the pushed callee was retired during the call: the invalidation word the caller's
    /// frame names (`LaneStack::invalidation_table`, left below the callee at `index - 1`) is set. Zero where
    /// the slot names no body, so a plain caller never reads as retired.
    #[inline(always)]
    fn caller_retired(a: &DirectAdmission) -> bool {
        let caller = (a.frames.saturating_sub(1) as usize) * core::mem::size_of::<usize>();
        let invalidations = word_at(a.payload, JS_STEP_INVALIDATION_TABLE) as usize;
        let word = word_at(invalidations, caller) as usize;
        word != 0 && word_at(word, 0) != 0
    }

    /// How the call ended, after the staged call (`returned`: whether it completed; its word is the call's
    /// value, stored by the settle). A completed call whose caller was retired during it is `Retired`, else
    /// `Next`. Not entered pops; an exception pops, is counted in the callee's cell and raises in the caller;
    /// any other status keeps the frames (the lane links them).
    #[inline(always)]
    pub(crate) fn ended(&self, returned: bool) -> CallOutcome<Word> {
        if returned {
            let value = self.returned.map_or(0, |body| body.value);
            let retired = self.admitted.as_ref().is_some_and(Self::caller_retired);
            // The row names the call's record itself (`step_leave_of`), so the pc here is not read.
            return if retired {
                CallOutcome::Retired { pc: 0, value }
            } else {
                CallOutcome::Next(value)
            };
        }
        let (Some(a), Some(body)) = (self.admitted, self.returned) else {
            return CallOutcome::NotEntered;
        };
        match CallOutcome::<Word>::decode(body.status, body.value, || 0) {
            CallOutcome::NotEntered => {
                Self::pop(&a);
                CallOutcome::NotEntered
            }
            CallOutcome::Threw { pc } => {
                Self::pop(&a);
                let counters = word_at(a.cell, CELL_COUNTERS_AT);
                StencilStage::from_hole(0).store_u64(
                    Region::EntryCell.mutable(),
                    a.cell as u64,
                    CELL_COUNTERS_AT as i32,
                    counters.wrapping_add(RAISED_RUN),
                );
                CallOutcome::Threw { pc }
            }
            outcome => outcome,
        }
    }
}
