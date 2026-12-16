//! The entry cell as staged rows: the one layout every projection reads at a call (the
//! interpreter's lane call, the u-jit's native call and the b-jit's call stencil) and the
//! admission a native call makes through it.

use super::concrete_projection::concrete_projection;
use super::Stage;
use super::region::Region;

/// The entry cell, one 64-byte line per function, the one definition every projection reads
/// (`entry-cell-contract.md`): the interpreter's lane call, the u-jit's native call and the b-jit's
/// call stencil. `entry` is the native validity: publish and withdraw write it (the stub means not
/// entered), so a caller reads no separate validity word. `facts` packs registers, room, params
/// and the entry kind, one load.
///
/// The cell is per function: the callee closure's `env`, `capture` and view are read from the
/// closure (`ScriptCallTarget`), so only per-function constants (`facts`) live here.
/// Writers: `entry`, `recovery` and `body` by publish/withdraw (`tier_machine`), `facts` once when the
/// function's view resolves its call shape (`CellFacts::of_function`), `counters` only on cold paths.
#[repr(C, align(64))]
pub(crate) struct EntryCellLayoutWords {
    pub(crate) entry: u64,
    /// The published body (owns the recovery space); read by leave and exit paths only.
    pub(crate) body: u64,
    pub(crate) facts: u64,
    /// The address of the published body's recovery space (`LaneMethod::recovery_space`).
    pub(crate) recovery: u64,
    /// Leaves (low half) and completions (high half), the tier machine's run statistics (`EntryCell::evidence`).
    pub(crate) counters: u64,
    /// The published body's scalar entry, which takes its numeric arguments in registers and answers a
    /// status and a number (`NumberReturn`); the stub, which answers a status that entered nothing, where
    /// the body has none. Written with `entry`.
    pub(crate) scalar: u64,
    /// The published b-jit body's row entry (`entry_rows`, the `rust-preserve-none` row ABI: window,
    /// context, receiver, captures; answers (word, status)), which a b-jit direct call row calls in
    /// place of `entry` so the C ABI's callee-saved registers are never saved; 0 for any other body.
    pub(crate) rows: u64,
    /// The published b-jit body's proven-arguments row entry: `entry_rows` past its Number guards (the
    /// guards `numbers` names), which a direct row calls when every argument `numbers` covers is proved a
    /// Number at the call; 0 where the body has none. The row entry (`rows`) otherwise.
    pub(crate) proven: u64,
    /// The parameter registers whose Number guards the proven entry skips, one bit each (a register at or past
    /// 64 sets all bits, so no call covers it). Zero where the entry guards no Number.
    pub(crate) numbers: u64,
    /// Whether the body reads its `this` from the activation's context header (`CONTEXT_THIS`): a direct row
    /// writes the receiver there only for such a body (1), never for another (0).
    pub(crate) uses_this: u64,
    /// The address of the published body's invalidation word (`LaneMethod::invalidation`), which a direct call's
    /// frame keeps in `LaneStack::invalidation_table` and its return reads; 0 for the stub.
    pub(crate) invalidation: u64,
}

/// The entry cell's word offsets in the designed layout (`EntryCellLayoutWords`).
pub struct CellLayout {
    pub entry_offset: i32,
    pub body_offset: i32,
    pub facts_offset: i32,
    pub recovery_offset: i32,
    pub counters_offset: i32,
    pub scalar_offset: i32,
    pub rows_offset: i32,
    pub proven_offset: i32,
    pub numbers_offset: i32,
    pub uses_this_offset: i32,
    pub invalidation_offset: i32,
}
pub const ENTRY_CELL: CellLayout = CellLayout {
    entry_offset: std::mem::offset_of!(EntryCellLayoutWords, entry) as i32,
    body_offset: std::mem::offset_of!(EntryCellLayoutWords, body) as i32,
    facts_offset: std::mem::offset_of!(EntryCellLayoutWords, facts) as i32,
    recovery_offset: std::mem::offset_of!(EntryCellLayoutWords, recovery) as i32,
    counters_offset: std::mem::offset_of!(EntryCellLayoutWords, counters) as i32,
    scalar_offset: std::mem::offset_of!(EntryCellLayoutWords, scalar) as i32,
    rows_offset: std::mem::offset_of!(EntryCellLayoutWords, rows) as i32,
    proven_offset: std::mem::offset_of!(EntryCellLayoutWords, proven) as i32,
    numbers_offset: std::mem::offset_of!(EntryCellLayoutWords, numbers) as i32,
    uses_this_offset: std::mem::offset_of!(EntryCellLayoutWords, uses_this) as i32,
    invalidation_offset: std::mem::offset_of!(EntryCellLayoutWords, invalidation) as i32,
};
#[allow(dead_code)] // read by the stencil build (`quench-bjit/stencils/call_rows.rs`), which includes this file
const CELL: CellLayout = ENTRY_CELL;
const _: () = assert!(
    std::mem::size_of::<EntryCellLayoutWords>() == 128
        && std::mem::align_of::<EntryCellLayoutWords>() == 64
);
/// The facts word: registers, room and params in 16-bit fields from the low end, then the entry fill
/// byte (`CellFacts::fill`), then the entry kind byte at the top (`ENTRY_ACTIVATES` for a plain
/// activation), which a shift alone reads.
const FACT_BITS: u32 = u16::BITS;
const ROOM_SHIFT: u32 = FACT_BITS;
const PARAMS_SHIFT: u32 = 2 * FACT_BITS;
const FILL_SHIFT: u32 = 3 * FACT_BITS;
const ENTRY_SHIFT: u32 = FILL_SHIFT + u8::BITS;
/// `CellFacts::fill` of a function whose activation starts every register `undefined`.
pub const FILL_ALL: u8 = u8::MAX;
pub const ENTRY_ACTIVATES: u64 = 0;
/// The entry kind of a function whose calls take a frame or an environment window, not a plain activation.
pub(crate) const ENTRY_FRAMED: u8 = ENTRY_ACTIVATES as u8 + 1;

/// Whether `needed` fits within `limit`, both unsigned (equal fits): the one compare every
/// admission is made of (parameters against arguments, stack words against a window).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn fits<S: Stage>(stage: &mut S, limit: S::Word, needed: S::Word) -> S::Cond {
    let over = stage.ult(limit, needed);
    stage.not(over)
}

/// Continues where `needed` fits within `limit` (`fits`); leaves at `miss` otherwise.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn admit_room<S: Stage>(
    stage: &mut S,
    limit: S::Word,
    needed: S::Word,
    miss: S::Miss,
) -> Option<()> {
    let holds = fits(stage, limit, needed);
    stage.guard(holds, miss)
}

concrete_projection!(
    /// `fits` on machine words, for the interpreter's own admission of a call: the same row the
    /// native tiers emit.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn concrete_fits(limit: u64, needed: u64) -> bool => admit_room, admitted
);

#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// The facts word as fields: what a publish writes and a planner reads back (the packing above,
/// once).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellFacts {
    pub registers: u16,
    pub room: u16,
    pub params: u16,
    /// The registers a native call starts `undefined` past its arguments (`RegisterRoots::entry_fill`),
    /// `FILL_ALL` for every one: the rest are written before any read, as the interpreter's window fill
    /// leaves them.
    pub(crate) fill: u8,
    pub entry: u8,
}

impl CellFacts {
    /// The facts of a function whose body needs `registers` words and takes `params` parameters: a plain
    /// activation (`plain`) or one whose calls take a frame or a window.
    pub const fn of_function(registers: u16, params: u16, fill: u16, plain: bool) -> Self {
        let fill = if fill < FILL_ALL as u16 {
            fill as u8
        } else {
            FILL_ALL
        };
        Self {
            registers,
            room: registers,
            params,
            fill,
            entry: if plain {
                ENTRY_ACTIVATES as u8
            } else {
                ENTRY_FRAMED
            },
        }
    }

    pub const fn word(self) -> u64 {
        self.registers as u64
            | (self.room as u64) << ROOM_SHIFT
            | (self.params as u64) << PARAMS_SHIFT
            | (self.fill as u64) << FILL_SHIFT
            | (self.entry as u64) << ENTRY_SHIFT
    }

    pub const fn of_word(word: u64) -> Self {
        Self {
            registers: word as u16,
            room: (word >> ROOM_SHIFT) as u16,
            params: (word >> PARAMS_SHIFT) as u16,
            fill: (word >> FILL_SHIFT) as u8,
            entry: (word >> ENTRY_SHIFT) as u8,
        }
    }
}

/// The room a body's entry or a native call needs and the lane stack holds, as stage words: the values
/// and the activations the stack admits past its top and pending activations, the recovery demand of
/// the body (`LaneRecoverySpace`). The room is a fact of the callee and the stack, never of the run's mode.
#[derive(Clone, Copy)]
pub struct EntryRoom<W> {
    /// The values past the stack's top (`LaneStack::values.room()`).
    pub values: W,
    /// The activations admitted past the pending ones (`activation_limit` less the count, saturating).
    pub activations: W,
    /// The values the body's recovery demand needs past the stack's top.
    pub need_values: W,
    /// The activations the body's recovery demand needs (0 for a body that makes none).
    pub need_activations: W,
}

/// Whether the room `room` names fits: the one admission of a lane body's entry and of a native call.
/// The values the window and the recovery demand need fit the stack's values; the activations the demand
/// needs fit the admitted ones, which a demand of none always does. The window is written before anything
/// runs, so its values are checked whether or not the stack holds an activation. Frames are not an input:
/// they never admit values the window lacks.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn room_fits<S: Stage>(stage: &mut S, room: EntryRoom<S::Word>) -> S::Cond {
    let values_fit = fits(stage, room.values, room.need_values);
    let activations_fit = fits(stage, room.activations, room.need_activations);
    stage.all(values_fit, activations_fit)
}

/// The lane room a native call is admitted in, as stage words (`admit_native`): the values and the
/// activations past the stack's top and count, the callee's reserve past its cell's room (its recovery
/// values and the frame context), and the activations its recovery and its own frame need.
#[derive(Clone, Copy)]
pub(crate) struct NativeStack<W> {
    pub values: W,
    pub activations: W,
    pub reserved: W,
    pub need_activations: W,
}

/// Admits a native call: leaving at `miss` unless the lane's room `stack` holds the cell's room past its
/// `reserved` values, by `room_fits` (the same rule a lane body's entry uses). Returns the room and the
/// window's fill, both read from the one facts word. Entry kind and argc are decided at site admission
/// or publish, so the admission does not read them.
#[allow(dead_code)] // read by the stencil build (`quench-bjit/stencils/call_rows.rs`), which includes this file
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn admit_native<S: Stage>(
    stage: &mut S,
    cell: S::Word,
    stack: NativeStack<S::Word>,
    miss: S::Miss,
) -> Option<(S::Word, S::Word)> {
    let facts = stage.load_u64(Region::EntryCell.readonly(), cell, CELL.facts_offset);
    let room = stage.shr_imm(facts, ROOM_SHIFT);
    let room = stage.and_imm(room, u64::from(u16::MAX));
    let need_values = stage.add(room, stack.reserved);
    let entry = EntryRoom {
        values: stack.values,
        activations: stack.activations,
        need_values,
        need_activations: stack.need_activations,
    };
    let holds = room_fits(stage, entry);
    stage.guard(holds, miss)?;
    Some((room, window_fill(stage, facts, room)))
}

/// The registers a native call writes into a cell's window, from the cell's facts word: its arguments
/// and `undefined` up to the cell's fill (`CellFacts::fill`), or the whole `room` where the fill is `FILL_ALL`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn window_fill<S: Stage>(stage: &mut S, facts: S::Word, room: S::Word) -> S::Word {
    let fill = stage.shr_imm(facts, FILL_SHIFT);
    let fill = stage.and_imm(fill, u64::from(u8::MAX));
    let all = stage.eq_imm(fill, u32::from(FILL_ALL));
    stage.select(all, room, fill)
}

/// The one guard of a call's bound target (a lane's script call entry, an image's call record):
/// the callee word `held` is the target's `callee`, and, where the frame reads one, the target's
/// admission word equals the run's (`admission`), as `((held - callee) | (admitted - run)) == 0`,
/// one branch. A tier holding the callee as a fact folds the guard away.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn guard_bound_target<S: Stage>(
    stage: &mut S,
    held: S::Word,
    callee: S::Word,
    admission: Option<(S::Word, S::Word)>,
    miss: S::Miss,
) -> Option<()> {
    let mut difference = stage.sub(held, callee);
    if let Some((admitted, run)) = admission {
        let other = stage.sub(admitted, run);
        difference = stage.or(difference, other);
    }
    let same = stage.eq_imm(difference, 0u32);
    stage.guard(same, miss)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::staged::Concrete;

    fn cell(
        registers: u64,
        room: u64,
        params: u64,
        entry: u64,
    ) -> EntryCellLayoutWords {
        let facts = registers | room << ROOM_SHIFT | params << PARAMS_SHIFT | entry << ENTRY_SHIFT;
        EntryCellLayoutWords {
            entry: 1,
            body: 0,
            facts,
            recovery: 0,
            counters: 0,
            scalar: 0,
            rows: 0,
            proven: 0,
            numbers: 0,
            uses_this: 0,
            invalidation: 0,
        }
    }

    /// Each word sits at the offset the layout names, in two 64-byte lines, and the layout's words are
    /// the order the contract lists.
    #[test]
    fn the_entry_cell_is_one_line_with_the_contract_offsets() {
        let offsets = [
            ENTRY_CELL.entry_offset,
            ENTRY_CELL.body_offset,
            ENTRY_CELL.facts_offset,
            ENTRY_CELL.recovery_offset,
            ENTRY_CELL.counters_offset,
            ENTRY_CELL.scalar_offset,
            ENTRY_CELL.rows_offset,
            ENTRY_CELL.proven_offset,
            ENTRY_CELL.numbers_offset,
            ENTRY_CELL.uses_this_offset,
            ENTRY_CELL.invalidation_offset,
        ];
        assert_eq!(offsets, [0, 8, 16, 24, 32, 40, 48, 56, 64, 72, 80]);
        assert_eq!(
            (
                std::mem::size_of::<EntryCellLayoutWords>(),
                std::mem::align_of::<EntryCellLayoutWords>()
            ),
            (128, 64)
        );
    }

    #[test]
    fn a_native_admission_is_the_room_rule() {
        let mut stage = Concrete::new();
        // The values stack holds `free` words past its top, with nothing reserved past the room and
        // the activations the call's own frame needs admitted.
        let mut admit = |cell: EntryCellLayoutWords, free: u64| {
            admit_native(
                &mut stage,
                std::ptr::addr_of!(cell) as u64,
                NativeStack {
                    values: free,
                    activations: u64::MAX,
                    reserved: 0,
                    need_activations: 1,
                },
                (),
            )
            .map(|(room, _)| room)
        };
        assert_eq!(
            admit(cell(5, 8, 2, 1), 100),
            Some(8),
            "kind and argc are not read"
        );
        assert_eq!(admit(cell(5, 8, 2, 0), 7), None);
    }
}
