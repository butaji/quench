//! What the solve proves of a call row's target, in the lowering's terms (`Proofs::target_at`).
use super::{Proofs, Site};
use crate::bytecode::Register;
use crate::staged::abstract_frame::Effect;

/// What the solve proves of the call a row makes (`Effect`'s call families), in the lowering's terms.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub enum Target {
    /// The host row proved the call only writes a line.
    Line,
    /// The host row answers the call with no callee of its own: a pure Lua numeral conversion (`Host::ParseNumber`), an
    /// undecided assert (`Host::Assert`), or a raise (`Host::Raise`), each answered by the closed frame's edges.
    Host,
    /// The one closed body the call's callee names.
    Direct(u32),
    /// A `super(...)` whose parent is the one closed body, entered with the frame's `this`; the construction answers `this`.
    Super(u32),
    /// A `super(...)` of an Error base: the one `this` record `Site` is tagged an Error record, its message written to it.
    SuperError(Site),
    /// A clock sample.
    Clock,
    /// An array construction with a dense length, held at its site.
    Allocated(Site),
    /// The callee is a finite set of known closures: the source functions of each, in site order.
    Among(Vec<u32>),
    /// The callee is read but its body is not one the solve names.
    Ambiguous,
    /// The row proves no callee at all.
    Unresolved,
}

/// Where the message an Error record holds comes from (`Proofs::message_at`): the register the construction passed, or
/// the empty string where it passed none (or `undefined`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageSource {
    Register(Register),
    Empty,
}

impl Proofs<'_> {
    /// The message the Error record a call row `pc` of `function` makes holds, decided by the solve's construction rule
    /// (`Abstract::error_construction`). `first` is the call's first argument register, `None` where it passes none: an
    /// Error record with no message, or `undefined` as a constant, holds the empty string. `None` where the row makes no
    /// Error record, or the solve releases the record (its message is one the solve does not see into).
    pub fn message_at(&self, function: u32, pc: usize, first: Option<Register>) -> Option<MessageSource> {
        let (Effect::Allocated(site) | Effect::SuperError(site)) = self.effect(function, pc)? else {
            return None;
        };
        self.stage.error_class(site)?;
        let Some(register) = first else {
            return Some(MessageSource::Empty);
        };
        self.stage.message_of(self.slot(function, pc, register)?)?;
        Some(match self.held_undefined(function, pc, register) {
            true => MessageSource::Empty,
            false => MessageSource::Register(register),
        })
    }
}
