//! The per-call steps of a lane's entry into a published body, as one staged row (`body_entry`):
//! the room the body's recovery demands (`room_fits`), the window at the stack's top filled with
//! the arguments passed to it (`protocol::fill_call`), the leaf call that makes the entry the
//! running leaf (`call_leaf::enter_leaf`), and the receiver the body runs with (`call_body::body_this`).
//! Stage-generic: the lane runs the row on machine words (`Concrete`), a tier emits the same steps.

use super::call::{EntryRoom, room_fits};
use super::call_body::body_this;
use super::call_leaf::{LeafContext, LeafEntry, enter_leaf};
use super::frame;
use super::protocol::fill_call;
use super::{Passed, Stage};

/// The bytes in one word of a window's registers and context.
const WORD: u64 = std::mem::size_of::<u64>() as u64;

/// The words of a body's entry: its room, its window at `top` with the `argc` values at `arguments`
/// as parameters, the leaf call's record at `leaf` with its `entry` and `context` words, and whether
/// the body binds no receiver (`lexical`).
#[derive(Clone, Copy)]
pub struct BodyEntry<W, C> {
    pub room: EntryRoom<W>,
    pub top: W,
    pub registers: u16,
    pub arguments: W,
    pub argc: u16,
    pub leaf: W,
    pub entry: LeafEntry<W>,
    pub context: LeafContext<W>,
    pub lexical: C,
}

/// Where a body entry leaves the lane: the receiver the body runs with, and the stack's top past
/// its window.
#[derive(Clone, Copy)]
pub struct BodyEntered<W> {
    pub receiver: W,
    pub top: W,
}

/// The entry of a published body the lane runs on its window (`BodyEntry`). The room is checked before
/// anything is written, so a miss (`None`) leaves the stack and the leaf as they were. Otherwise the
/// window's registers are filled and its arguments copied, the leaf is made the running call, and the
/// receiver is the body's `this` (`body_this`). The stack's top moves past the window's registers and
/// context words, which the caller sets.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn body_entry<S: Stage>(
    stage: &mut S,
    entry: BodyEntry<S::Word, S::Cond>,
    miss: S::Miss,
) -> Option<BodyEntered<S::Word>> {
    let words = u64::from(entry.registers) + frame::CONTEXT_WORDS as u64;
    // The window's words join the demand rather than leave the room, so a room smaller than the
    // window cannot wrap into a fit.
    let need_values = stage.add_imm(entry.room.need_values, words);
    let fits = room_fits(stage, EntryRoom { need_values, ..entry.room });
    stage.guard(fits, miss)?;
    fill_call(
        stage,
        entry.top,
        &[],
        Passed::Window {
            arguments: entry.arguments,
            count: entry.argc,
        },
        entry.registers,
    );
    enter_leaf(stage, entry.leaf, entry.top, entry.entry, entry.context);
    let receiver = body_this(stage, entry.context.this, entry.lexical);
    let top = stage.add_imm(entry.top, words * WORD);
    Some(BodyEntered { receiver, top })
}
