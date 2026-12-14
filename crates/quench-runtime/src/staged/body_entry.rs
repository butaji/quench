//! The per-call steps of a lane's entry into a published body, as one staged row (`body_entry`):
//! the room the body's recovery demands (`room_fits`), the window at the stack's top filled with
//! the arguments passed to it (`protocol::fill_call`), the leaf call that makes the entry the
//! running leaf (`call_leaf::enter_leaf`), and the receiver the body runs with (`call_body::body_this`).
//! Stage-generic: the lane runs the row on machine words (`Concrete`), a tier emits the same steps.

use super::call_body::body_this;
use super::call_leaf::{LeafContext, LeafEntry, enter_leaf};
use super::frame;
use super::protocol::fill_call;
use super::{Passed, Stage};

/// The bytes in one word of a window's registers and context.
const WORD: u64 = std::mem::size_of::<u64>() as u64;

/// The room a body's entry needs and the lane stack holds, as stage words: the values and the
/// activations the stack admits, the recovery demand (`LaneRecoverySpace`) of the body, and the
/// flags `room_fits` reads.
#[derive(Clone, Copy)]
pub struct EntryRoom<W, C> {
    /// The values past the stack's top (`LaneStack::values.room()`).
    pub values: W,
    /// The activations admitted past the pending ones (`activation_limit` less the count, saturating).
    pub activations: W,
    /// The values the body's recovery demand needs past the stack's top.
    pub need_values: W,
    /// The activations the body's recovery demand needs.
    pub need_activations: W,
    /// Whether the stack holds an activation (`LaneStack::has_frames`).
    pub frames: C,
    /// Whether the lane runs its script calls (`script_calls`).
    pub script_calls: C,
}

/// The words of a body's entry: its room, its window at `top` with the `argc` values at `arguments`
/// as parameters, the leaf call's record at `leaf` with its `entry` and `context` words, and whether
/// the body binds no receiver (`lexical`).
#[derive(Clone, Copy)]
pub struct BodyEntry<W, C> {
    pub room: EntryRoom<W, C>,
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

/// Whether the room `room` names fits, as the lane's entry decides it: a body whose recovery demands no
/// activations fits where the stack holds no activation or its values cover the demand; any other
/// fits where the lane runs script calls, the activations and values it demands are admitted.
#[inline(always)]
pub fn room_fits<S: Stage>(stage: &mut S, room: EntryRoom<S::Word, S::Cond>) -> S::Cond {
    let values_short = stage.ult(room.values, room.need_values);
    let values_fit = stage.not(values_short);
    let activations_short = stage.ult(room.activations, room.need_activations);
    let activations_fit = stage.not(activations_short);
    let needs_none = stage.eq_imm(room.need_activations, 0u64);
    let no_frames = stage.not(room.frames);
    let frameless = stage.any(no_frames, values_fit);
    let inlined_free = stage.all(needs_none, frameless);
    let within = stage.all(activations_fit, values_fit);
    let scripted = stage.all(within, room.script_calls);
    stage.any(inlined_free, scripted)
}

/// The entry of a published body the lane runs on its window (`BodyEntry`). The room is checked before
/// anything is written, so a miss (`None`) leaves the stack and the leaf as they were. Otherwise the
/// window's registers are filled and its arguments copied, the leaf is made the running call, and the
/// receiver is the body's `this` (`body_this`). The stack's top moves past the window's registers and
/// context words, which the caller sets.
#[inline(always)]
pub fn body_entry<S: Stage>(
    stage: &mut S,
    entry: BodyEntry<S::Word, S::Cond>,
    miss: S::Miss,
) -> Option<BodyEntered<S::Word>> {
    let words = u64::from(entry.registers) + frame::CONTEXT_WORDS as u64;
    let words_word = stage.constant(words);
    let values = stage.sub(entry.room.values, words_word);
    let fits = room_fits(stage, EntryRoom { values, ..entry.room });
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
