//! The activation as one staged step (`step_activation_of`): the call protocol's order over any
//! window a callee runs on. The host binds the passed values, the stacks admit the window
//! (`admit_activation`), the window is laid out (`EntersWindow`, each window kind's own row), and
//! the host pushes the activation record. What the tier owns stays behind `ActivationCall`.

use super::call::admit_room;
use super::concrete_projection::concrete_projection;
use super::{Passed, Stage};

/// A window's layout over the callee's registers: the row that writes it.
pub trait EntersWindow<S: Stage>: Copy {
    /// Writes the window whose register 0 is `registers`.
    fn enter(self, stage: &mut S, registers: S::Word);
}

/// A plain window: its `live` registers `undefined`, then the `count` values passed from
/// `arguments` in its first registers (`protocol::fill_call`); a register past `live` is dead at entry.
#[derive(Clone, Copy)]
pub struct PlainWindow<W> {
    pub arguments: W,
    pub count: u16,
    pub live: u16,
}

impl<S: Stage> EntersWindow<S> for PlainWindow<S::Word> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn enter(self, stage: &mut S, registers: S::Word) {
        let passed = Passed::Window {
            arguments: self.arguments,
            count: self.count,
        };
        super::protocol::fill_call(stage, registers, &[], passed, self.live);
    }
}

/// The host work of entering an admitted window.
pub trait EntersCall<S: Stage> {
    /// Where the entered call continues: the callee's registers and first record.
    type Out;
    /// What the window binds past its values (an `arguments` local), made before the room is admitted.
    type Bound: Copy;
    /// The window the callee runs on.
    type Window: EntersWindow<S>;
    /// The window's register 0 and its layout for `argc` kept values, its rest array gathered.
    fn window(&mut self, stage: &mut S, argc: u16) -> (S::Word, Self::Window);
    /// The window entered at `registers`: the bound locals written, the values' top moved, the
    /// activation pushed.
    fn entered(
        &mut self,
        stage: &mut S,
        registers: S::Word,
        bound: (u16, Self::Bound),
    ) -> Self::Out;
}

/// The host work of an activation before its window: binding the passed values and the stacks' room.
pub trait ActivationCall<S: Stage> {
    /// How the admitted window is entered.
    type Entry: EntersCall<S>;
    /// Where a call the activation declines continues.
    type Declined;
    /// How many values the window keeps, and its bound locals; `Err` answers before any effect.
    fn bind(&mut self) -> Result<(u16, Bound<S, Self>), Activated<S, Self>>;
    /// The admission's words for `argc` kept values: the records and their limit, then the values'
    /// free words and the words the window needs.
    fn room(&mut self, stage: &mut S, argc: u16) -> [(S::Word, S::Word); 2];
    /// Where a call the stacks have no room for continues (the stack grows in a frame).
    fn no_room(&mut self, argc: u16) -> Self::Declined;
    /// The entry the admitted window takes.
    fn entry(&mut self) -> &mut Self::Entry;
}

/// What an activation's window binds past its values.
pub type Bound<S, A> = <<A as ActivationCall<S>>::Entry as EntersCall<S>>::Bound;
/// An activation's answer: its entry's continuation, or where the declined call continues.
pub type Activated<S, A> = Result<
    <<A as ActivationCall<S>>::Entry as EntersCall<S>>::Out,
    <A as ActivationCall<S>>::Declined,
>;

/// Continues where an activation fits both stacks: `activations` records below `limit` (the
/// record stack's one more must fit), and `needed` words (the target's room plus the values kept
/// past its parameters) within the values' `free` words. Leaves at `miss` otherwise, where the
/// tier grows the stack in a frame (`lane_script_call_frame`).
///
/// Reads nothing; the tier loaded the four words.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn admit_activation<S: Stage>(
    stage: &mut S,
    room: [(S::Word, S::Word); 2],
    miss: S::Miss,
) -> Option<()> {
    let [(activations, limit), (free, needed)] = room;
    let next = stage.add_imm(activations, 1u64);
    admit_room(stage, limit, next, miss)?;
    admit_room(stage, free, needed, miss)
}

concrete_projection!(
    /// `admit_activation` on machine words, for the interpreter's own admission.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn concrete_admits_activation(room: [(u64, u64); 2]) -> bool => admit_activation, admitted
);

/// An admitted window's entry: the window is laid out (`EntersWindow`), then the host pushes the
/// activation.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_entry_of<S: Stage, E: EntersCall<S>>(
    stage: &mut S,
    call: &mut E,
    bound: (u16, E::Bound),
) -> E::Out {
    let (registers, window) = call.window(stage, bound.0);
    window.enter(stage, registers);
    call.entered(stage, registers, bound)
}

/// A callee's activation: the host binds its values, the stacks admit the window
/// (`admit_activation`, leaving at `miss` to `ActivationCall::no_room`), and the window is entered
/// (`step_entry_of`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_activation_of<S: Stage, A: ActivationCall<S>>(
    stage: &mut S,
    call: &mut A,
    miss: S::Miss,
) -> Activated<S, A> {
    let (argc, bound) = match call.bind() {
        Ok(bound) => bound,
        Err(out) => return out,
    };
    let room = call.room(stage, argc);
    if admit_activation(stage, room, miss).is_none() {
        return Err(call.no_room(argc));
    }
    Ok(step_entry_of(stage, call.entry(), (argc, bound)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn admits(activations: u64, limit: u64, free: u64, needed: u64) -> bool {
        concrete_admits_activation([(activations, limit), (free, needed)])
    }

    #[test]
    fn admission_is_the_record_limit_and_the_values_room() {
        assert!(admits(3, 4, 10, 10));
        assert!(
            !admits(4, 4, 10, 10),
            "the limit counts the records, the new one included"
        );
        assert!(!admits(3, 4, 9, 10));
    }
}
