//! The activation as one staged step (`step_activation_of`): the call protocol's order over any
//! window a callee runs on. The host binds the passed values, the stacks admit the window
//! (`admit_activation`), the window is laid out (`EntersWindow`, each window kind's own row), and
//! the host pushes the activation record. What the tier owns stays behind `ActivationCall`.

use super::call::admit_room;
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
    #[inline(always)]
    fn enter(self, stage: &mut S, registers: S::Word) {
        let passed = Passed::Window { arguments: self.arguments, count: self.count };
        super::protocol::fill_call(stage, registers, &[], passed, self.live);
    }
}

/// The host work of an activation: each answer where the call leaves the row is the tier's
/// continuation (`Out`).
pub trait ActivationCall<S: Stage> {
    /// Where the call continues: the callee's entry, or the path that takes the call otherwise.
    type Out;
    /// What the window binds past its values (an `arguments` local), made before the room is admitted.
    type Bound: Copy;
    /// The window the callee runs on.
    type Window: EntersWindow<S>;
    /// How many values the window keeps, and its bound locals; `Err` declines before any effect.
    fn bind(&mut self) -> Result<(u16, Self::Bound), Self::Out>;
    /// The admission's words for `argc` kept values: the records and their limit, then the values'
    /// free words and the words the window needs.
    fn room(&mut self, stage: &mut S, argc: u16) -> [(S::Word, S::Word); 2];
    /// Where a call the stacks have no room for continues (the stack grows in a frame).
    fn no_room(&mut self, argc: u16) -> Self::Out;
    /// The window's register 0 and its layout, its rest array gathered.
    fn window(&mut self, stage: &mut S, argc: u16) -> (S::Word, Self::Window);
    /// The window entered at `registers`: the bound locals written, the values' top moved, the
    /// activation pushed.
    fn entered(&mut self, stage: &mut S, registers: S::Word, bound: (u16, Self::Bound)) -> Self::Out;
}

/// Continues where an activation fits both stacks: `activations` records below `limit` (the
/// record stack's one more must fit), and `needed` words (the target's room plus the values kept
/// past its parameters) within the values' `free` words. Leaves at `miss` otherwise, where the
/// tier grows the stack in a frame (`lane_script_call_frame`).
///
/// Reads nothing; the tier loaded the four words.
#[inline(always)]
pub(crate) fn admit_activation<S: Stage>(
    stage: &mut S,
    (activations, limit): (S::Word, S::Word),
    (free, needed): (S::Word, S::Word),
    miss: S::Miss,
) -> Option<()> {
    let next = stage.add_imm(activations, 1u64);
    admit_room(stage, limit, next, miss)?;
    admit_room(stage, free, needed, miss)
}

/// A callee's activation: the host binds its values, the stacks admit the window
/// (`admit_activation`, leaving at `miss` to `ActivationCall::no_room`), the window is laid out, and
/// the host pushes the activation.
#[inline(always)]
pub fn step_activation_of<S: Stage, A: ActivationCall<S>>(stage: &mut S, call: &mut A, miss: S::Miss) -> A::Out {
    let (argc, bound) = match call.bind() {
        Ok(bound) => bound,
        Err(out) => return out,
    };
    let [records, values] = call.room(stage, argc);
    if admit_activation(stage, records, values, miss).is_none() {
        return call.no_room(argc);
    }
    let (registers, window) = call.window(stage, argc);
    window.enter(stage, registers);
    call.entered(stage, registers, (argc, bound))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::staged::Concrete;

    fn admits(activations: u64, limit: u64, free: u64, needed: u64) -> bool {
        admit_activation(&mut Concrete::new(std::ptr::null()), (activations, limit), (free, needed), ()).is_some()
    }

    #[test]
    fn admission_is_the_record_limit_and_the_values_room() {
        assert!(admits(3, 4, 10, 10));
        assert!(!admits(4, 4, 10, 10), "the limit counts the records, the new one included");
        assert!(!admits(3, 4, 9, 10));
    }
}
