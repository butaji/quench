//! Word addressing and the words loop runner: the byte arithmetic of a stage's words, the record
//! spaces its store barrier reads, and the loop an interpreter-style stage runs (`run_words_loop`).

use crate::bytecode::Register;

/// Bytes in one word of memory a stage addresses (a register of a window is one).
const WORD_BYTES: u32 = std::mem::size_of::<u64>() as u32;

/// The byte offset of word `index` from a base.
#[inline(always)]
pub fn word_offset(index: Register) -> i32 {
    (u32::from(index.raw()) * WORD_BYTES) as i32
}

/// The byte count of `index` words.
#[inline(always)]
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
#[inline(always)]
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
