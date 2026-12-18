//! The call rows: a helper call and the direct call through a callee's entry cell, the reloads
//! after them, and the leave that passes a (status, word) through. Contracts, all of them:
//!
//! Registers and stack. A row is entered and left like every row (`rows.rs`): frame in r12,
//! context (`CallContext`) in r13, pinned ints r14, r15, rdi, rsi, pinned doubles xmm0..7, and
//! its successor is a `become` through a hole. A call row makes exactly one SysV call, through
//! an address it loads with `movabs` from a value hole into a register (`call reg`: the one
//! form `build.rs` allows beside `jmp`/`jcc`, in rows named `call_*` only). Across that call
//! r12 and r13 live in the C ABI's callee-saved registers and the stack is 16-byte aligned by
//! the compiler's own frame, which is popped before the `become`. **Every pinned register is
//! dead from the call on**: the planner spills the live ones to their frame slots before the
//! row (the `Spill` rows, as canonical tagged words) and reloads the ones live after it with
//! the `reload_*` rows, so the row passes zeros to its successors, and a successor that
//! leaves does not spill (the frame is already canonical).
//!
//! Helper row `call_helper`: holes V0 = the call record's pc (the fourth helper argument), V1 =
//! the helper's address (`body_call_helper`); vm, residual and lane context come from the
//! dispatch payload behind the context. Successors: COMPLETED continues at NEXT; MISSED
//! (nothing ran) leaves at the call's pc through EXIT0 (a leave that does not spill); LEFT and
//! TERMINATED leave through EXIT1 with the (status, word) in r14, r15 (`leave_status`); BRANCHED
//! (a step that took its conditional jump) continues at TAKEN, the reloads of the registers live
//! at the jump's target.
//!
//! Direct row `call_direct_a<N>_<strict|sloppy|lexical>[_unchecked][_window]`: hole V0 = the address of the site's
//! `CallRecord`. A checked row compares the callee word (the `_unchecked` row, whose callee a Stable fact
//! holds, does not read the callee register) and (sloppy) binds the receiver (an arrow, lexical, binds
//! none: its body finds its `this` in its environment, as `body_call_helper` passes it), admits the call with the
//! shared `admit_native` row (one room check) plus the plain depth bound,
//! writes `N` arguments and `undefined` for the rest into the callee's window at the lane
//! stack's top, pushes the body's plain header (depth bumped, its body in the body table), calls the cell's entry with the body ABI (context,
//! this, captures, window) and handles the returned (status, word) as the u-jit's direct call
//! does. The arguments come from the places the record names (`argument_places`): a leading
//! argument may be a pinned register's value (read from the entry state, its spill elided by the
//! planner when it is dead after the call), else the window slot. The `_window` row is the same row
//! for a call whose arguments are all in the window: it reads no place, so it has no place branches
//! (the planner names it when no leading argument is pinned; argc 0 has no such row). Successors: refusal before any effect, or a callee that was not entered (the stub),
//! goes to NEXT, which the planner makes the helper row; a completion stores the word to the
//! call's register and goes to TAKEN (the reloads); any other status leaves through EXIT0 with
//! (status, word) in r14, r15, the callee's body frames kept for the lane to materialize.
//!
//! The fixed shard (`fixed_rows`) defines the helper rows; the direct and reload rows are the call shards'
//! (`stencil_family = "call"`), each including its slice of them (`QUENCH_STENCIL_CALL_ROWS`). The leave
//! routine `leave_status` is the entry file's (`entry.rs`), and the exit row `exit_here` is `rows.rs`'s.
//!
//! Exit row `exit_here`: leaves through EXIT0 with every register as it came, so the exit stub
//! writes the live pinned registers back: the lowering of an instruction whose operation only
//! the interpreter runs.

#[cfg(stencil_family = "call")]
use crate::codes::{LAST_INT_PIN, PIN, PINF};
#[cfg(stencil_family = "call")]
use crate::direct_frame::{Direct, LEXICAL, SLOPPY, STRICT};
use crate::words::{payload, word_at};
#[cfg(stencil_family = "call")]
use crate::layout::call_record::DirectHole;
use crate::layout::call_record::{HelperHole, LANE_BODY_RETIRED, Leave, Outcome, helper_outcome};
use crate::layout::{JS_STEP_CALLEE_ACC, JS_STEP_LANE_CONTEXT, JS_STEP_RESIDUAL, JS_STEP_VM};
use crate::stage::bound_stage;
#[cfg(stencil_family = "call")]
use crate::stage::StencilStage;
#[cfg(stencil_family = "call")]
use crate::staged::call_outcome::{CallOutcome, Word};
use crate::staged::call_outcome::{
    LANE_BODY_NOT_ENTERED, LANE_BODY_RETURNED, NATIVE_JS_STOPPED, TERMINATED_STATUS,
};
use crate::staged::protocol::step_leave_of;
#[cfg(stencil_family = "call")]
use crate::staged::region::Region;
#[cfg(stencil_family = "call")]
use crate::staged::{Held, Pinned, Stage, Step};
use crate::words::{S, dead, hole64, leaving};
use crate::{HOLE_NEXT, HOLE_TAKEN, HOLE_EXIT0, Value};
#[cfg(fixed_rows)]
use crate::HOLE_EXIT1;
use core::mem::transmute;

/// A semantic helper (`body_call_helper`): (vm, residual, lane context, call pc) -> status.
type Helper = unsafe extern "C" fn(u64, u64, u64, u64) -> u64;

/// The helper at hole V1 as a *branch*: Mach-O arm64 allows a branch into text but not an
/// absolute word there, so on Apple AArch64 the row calls the hole's symbol directly and the
/// image links the branch to the helper (`Reloc::Arm64Call`). A process binds the address directly.
#[cfg(all(target_arch = "aarch64", target_vendor = "apple"))]
unsafe extern "C" {
    #[link_name = "HOLE_V1_BRANCH"]
    fn helper_branch(
        vm: u64,
        residual: u64,
        context: u64,
        call_pc: u64,
        first: u64,
        imm: u64,
    ) -> u64;
}


/// The lane left by `leave` at the call `pc` (`protocol::step_leave_of` records a raise's pc in the payload).
#[inline(always)]
fn leave_by(s: &S, leave: Leave, payload: usize, pc: u64) -> S {
    let (status, word) = step_leave_of(&mut bound_stage(&s, 0), leave, payload as u64, pc);
    // A retired body's leave carries the value its call completed with (`body_call_status`), held at `callee_acc`.
    let word = if leave == Leave::Retired {
        word_at(word_at(payload, JS_STEP_CALLEE_ACC) as usize, 0)
    } else {
        word
    };
    leaving(s, status, word)
}

/// A packed step helper (`body_step_packed_in_lane`): (vm, residual, lane context, call pc, first word, immediate) -> status.
type HelperPacked = unsafe extern "C" fn(u64, u64, u64, u64, u64, u64) -> u64;

/// One helper row body, expanded for each entry (`PACKED`): the semantic helper at hole V1 runs the step at the
/// call pc (hole V0), which for `PACKED` also takes the instruction's words (holes V2, V3) so it runs without
/// decoding the record. The status the helper answers picks the successor.
macro_rules! helper_row {
    ($(#[$doc:meta])* $name:ident, $packed:expr, $linked:expr) => {
        row_abi!(row_entry $(#[$doc])* $name, s, {
            const PACKED: bool = $packed;
            let payload = payload(&s);
            let (vm, residual, context) = (word_at(payload, JS_STEP_VM), word_at(payload, JS_STEP_RESIDUAL), word_at(payload, JS_STEP_LANE_CONTEXT));
            let pc = hole64::<{ HelperHole::CallPc as u8 }>();
            let (first, imm) = if PACKED {
                (hole64::<{ HelperHole::PackedFirst as u8 }>(), hole64::<{ HelperHole::PackedImm as u8 }>())
            } else {
                (0, 0)
            };
            #[allow(unused_labels)]
            let status = 'call: {
                #[cfg(all(target_arch = "aarch64", target_vendor = "apple"))]
                if $linked {
                    break 'call helper_branch(vm, residual, context, pc, first, imm);
                }
                let address = hole64::<{ HelperHole::Helper as u8 }>() as usize;
                if PACKED {
                    let helper: HelperPacked = transmute(address);
                    helper(vm, residual, context, pc, first, imm)
                } else {
                    let helper: Helper = transmute(address);
                    helper(vm, residual, context, pc)
                }
            };
            match helper_outcome(status) {
                Outcome::Next => go!(HOLE_NEXT, dead(&s)),
                Outcome::Taken => go!(HOLE_TAKEN, dead(&s)),
                Outcome::Missed => {
                    core::hint::cold_path();
                    go!(HOLE_EXIT0, dead(&s))
                }
                Outcome::Leaves(leave) => {
                    core::hint::cold_path();
                    go!(HOLE_EXIT1, leave_by(&s, leave, payload, hole64::<{ HelperHole::CallPc as u8 }>()))
                }
            }
        });
    };
}

#[cfg(fixed_rows)]
helper_row!(
    /// Helper row `call_helper`: holes V0 = the call record's pc (the fourth helper argument), V1 =
    /// the helper's address (`body_call_helper`); vm, residual and lane context come from the dispatch payload
    /// behind the context. Successors: COMPLETED continues at NEXT; MISSED (nothing ran) leaves at the call's
    /// pc through EXIT0 (a leave that does not spill); LEFT and TERMINATED leave through EXIT1 with the
    /// (status, word) in r14, r15 (`leave_status`); BRANCHED (a step that took its conditional jump) continues
    /// at TAKEN, the reloads of the registers live at the jump's target.
    call_helper, false, false);

#[cfg(fixed_rows)]
helper_row!(
    /// Helper row `call_helper_packed`: `call_helper` with the instruction its planner decoded passed as holes
    /// V2 and V3, so the helper runs it without decoding the record again. Its successors and exits are `call_helper`'s.
    call_helper_packed, true, false);

#[cfg(all(fixed_rows, target_arch = "aarch64", target_vendor = "apple"))]
helper_row!(call_helper_linked, false, true);
#[cfg(all(fixed_rows, target_arch = "aarch64", target_vendor = "apple"))]
helper_row!(call_helper_packed_linked, true, true);

/// The direct call: the staged call (`invoke::invoke`, its `enter_direct`) over the row's frame
/// (`Places<direct_frame::Direct>`), which holds the record's plan, the argument places, admission, the
/// entry and the settle; how the call ended is the frame's after the step.
#[cfg(stencil_family = "call")]
#[inline(always)]
unsafe fn enter<const ARGC: usize, const MODE: u8, const CHECKED: bool, const PLACED: bool>(
    s: &S,
) -> CallOutcome<Word> {
    let record = hole64::<{ DirectHole::Record as u8 }>() as usize;
    let mut stage = StencilStage::from_hole(0);
    let mut frame = crate::places::Places::new::<0, 0, 0>(*s)
        .with_view(Direct::<ARGC, MODE, CHECKED, PLACED>::new(record));
    let site = frame.view.site(&frame.s);
    let returned = matches!(
        crate::staged::invoke::invoke(&mut stage, &mut frame, (), site),
        Step::Value(_)
    );
    frame.view.ended(returned)
}

#[cfg(stencil_family = "call")]
macro_rules! direct_row {
    ($name:ident, $argc:expr, $mode:expr, $checked:expr, $placed:expr) => {
        row_abi!(row_entry $name, s, {
            match enter::<{ $argc }, { $mode }, { $checked }, { $placed }>(&s) {
                CallOutcome::Next(_) => go!(HOLE_TAKEN, dead(&s)),
                CallOutcome::NotEntered => {
                    core::hint::cold_path();
                    go!(HOLE_NEXT, dead(&s))
                }
                CallOutcome::Threw { .. } => {
                    core::hint::cold_path();
                    go!(
                        HOLE_EXIT0,
                        leave_by(&s, Leave::Raised, payload(&s), hole64::<{ DirectHole::CallPc as u8 }>())
                    )
                }
                CallOutcome::Retired { value, .. } => {
                    core::hint::cold_path();
                    // The call's record is named first (`step_leave_of`), then the callee's value leaves with the status.
                    let pc = hole64::<{ DirectHole::CallPc as u8 }>();
                    step_leave_of(&mut bound_stage(&s, 0), Leave::Retired, payload(&s) as u64, pc);
                    go!(HOLE_EXIT0, leaving(&s, LANE_BODY_RETIRED, value))
                }
                CallOutcome::Exit(word) => {
                    core::hint::cold_path();
                    go!(HOLE_EXIT0, leaving(&s, NATIVE_JS_STOPPED, word))
                }
                CallOutcome::Returned { value, .. } => {
                    core::hint::cold_path();
                    go!(HOLE_EXIT0, leaving(&s, LANE_BODY_RETURNED, value))
                }
                CallOutcome::Terminated => {
                    core::hint::cold_path();
                    go!(HOLE_EXIT0, leaving(&s, TERMINATED_STATUS, 0))
                }
                // The other outcomes name no body status: a direct call's `ended` never yields them.
                _ => {
                    core::hint::cold_path();
                    go!(HOLE_EXIT0, leaving(&s, LANE_BODY_NOT_ENTERED, 0))
                }
            }
        });
    };
}


/// A pinned register back from the tagged word a `Spill` row wrote to the frame slot at hole 0. The spill
/// proved the word (an int word, a Number), so the reload proves nothing again: an int pin takes its low
/// 32 bits, a double pin the binary64 the Number fact decodes (`Float64::of_number`). Backend glue: the
/// planner's spill slots, which no protocol row names.
#[cfg(stencil_family = "call")]
#[inline(always)]
unsafe fn reload<const P: u8>(s: S) -> S {
    let mut s = s;
    let mut stage = bound_stage(&s, 0);
    let at = stage.site(0); // the spill's frame slot (first value hole), holding the word the spill wrote
    let word = stage.load_site(Region::Frame.mutable(), s.frame as u64, at);
    match P {
        PIN..=LAST_INT_PIN => s.p[(P - PIN) as usize] = word as u32 as usize,
        _ => {
            let number = crate::staged::Float64::of_number(&mut stage, Held::pinned(word, Pinned::float64()));
            s.f[(P - PINF) as usize] = f64::from_bits(number.word());
        }
    }
    s
}

#[cfg(stencil_family = "call")]
macro_rules! reload_row {
    ($name:ident, $place:expr) => {
        row_abi!(row_entry $name, s, { go!(HOLE_NEXT, reload::<{ $place }>(s)) });
    };
}

// The direct-call and reload row instances, one per argc, mode, identity check and window variant, and one
// reload per pinned place (build/call_rows.rs).
#[cfg(stencil_family = "call")]
include!(env!("QUENCH_STENCIL_CALL_ROWS"));
