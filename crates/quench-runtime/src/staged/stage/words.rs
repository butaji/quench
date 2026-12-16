//! Word addressing and the words loop runner: the byte arithmetic of a stage's words, the record
//! spaces its store barrier reads, and the loop an interpreter-style stage runs (`run_words_loop`).

use crate::bytecode::Register;

/// Bytes in one word of memory a stage addresses (a register of a window is one).
const WORD_BYTES: u32 = std::mem::size_of::<u64>() as u32;

/// The byte offset of word `index` from a base.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn word_offset(index: Register) -> i32 {
    i32::from(index) * WORD_BYTES as i32
}

/// The byte count of `index` words.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn word_bytes(index: u16) -> u64 {
    u64::from(u32::from(index) * WORD_BYTES)
}

/// The record space whose barrier a store consults (`Stage::store_gate`): an ordinary object's, or
/// a function record's, whose own properties are an `Object` at `NATIVE_FUNCTION_LAYOUT.object_offset`.
/// The two spaces share one block layout, so the gate's reading is one implementation that differs
/// only in the mark block list it starts from.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum StagedRecordSpace {
    Object,
    Function,
}

/// `Stage::loop_words` on a stage that runs its rows (machine words, `bool` conditions: the
/// interpreter's `Concrete`, the b-jit's stencil stage): runs `body` until it says stop, and
/// answers the words it last produced. One body for both, so they cannot drift apart.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn run_words_loop<S, const N: usize>(
    stage: &mut S,
    init: [u64; N],
    mut body: impl FnMut(&mut S, [u64; N]) -> (bool, [u64; N]),
) -> [u64; N] {
    let mut state = init;
    loop {
        let (go_on, next) = body(stage, state);
        state = next;
        if !go_on {
            return state;
        }
    }
}

/// Default `Stage::choose_leaving` over `Stage::choose`: tracks arm exit via a local flag.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn choose_leaving_by_rows<S: super::super::Stage + ?Sized>(
    stage: &mut S,
    cond: S::Cond,
    then: impl FnOnce(&mut S) -> Option<S::Word>,
    otherwise: impl FnOnce(&mut S) -> Option<S::Word>,
) -> Option<S::Word> {
    let left = std::cell::Cell::new(false);
    let word = stage.choose(
        cond,
        |stage| {
            then(stage).unwrap_or_else(|| {
                left.set(true);
                stage.constant(0)
            })
        },
        |stage| {
            otherwise(stage).unwrap_or_else(|| {
                left.set(true);
                stage.constant(0)
            })
        },
    );
    (!left.get()).then_some(word)
}

/// The word of a condition: the arm `decided` picks where the stage knows it, else `undecided` runs both arms and
/// joins them. Each stage supplies only how its undecided arms run and join.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in crate::staged) fn choose_decided<S, W, A, B>(
    stage: &mut S,
    decided: Option<bool>,
    then: A,
    otherwise: B,
    undecided: impl FnOnce(&mut S, A, B) -> W,
) -> W
where
    A: FnOnce(&mut S) -> W,
    B: FnOnce(&mut S) -> W,
{
    match decided {
        Some(true) => then(stage),
        Some(false) => otherwise(stage),
        None => undecided(stage, then, otherwise),
    }
}

/// Default `Stage::effect_if` over `Stage::choose`: runs `then` or `cold` without joining values.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn effect_if_by_rows<S: super::super::Stage + ?Sized>(
    stage: &mut S,
    cond: S::Cond,
    then: impl FnOnce(&mut S),
    cold: impl FnOnce(&mut S),
) {
    stage.choose(
        cond,
        |stage| {
            then(stage);
            stage.constant(0)
        },
        |stage| {
            cold(stage);
            stage.constant(0)
        },
    );
}
