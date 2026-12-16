//! The thrown values a solved block leaves to its handlers or out of the function: what each raise and each throwing
//! call joins into the block's handlers (`Flow::caught`, `Flow::caught_kinds`), what the function throws out of itself,
//! and the kinds each handler binds (`Flow::caught_targets`).
use super::*;
use quench_facts::thrown::{Caught, Thrown};
use crate::staged::abstract_frame::Raised;
use crate::staged::thrown::raised;
use crate::bitset::BitSet;
use crate::bytecode::ControlEdge;
use crate::compile::aot_facts::Blocks;
use crate::staged::abstract_host::HostObject;

/// What the solved effect of a call row says about the throws of the call. Every effect is classified explicitly,
/// so a new effect cannot fall into the unresolved case by omission.
#[derive(Clone, Copy)]
enum CallThrows {
    /// The callee or argument pack is not settled yet: the row joins nothing until the solve revisits it.
    Pending,
    /// A host edge that declares what it throws (`host_throws`), and completes normally otherwise.
    Host,
    /// The row always raises the value `Raised` names.
    Raised(Raised),
    /// An undecided assert: it may raise its message, or the assertion text, although its result is normal.
    Assert(Raised),
    /// The row completes normally and throws nothing.
    Normal,
    /// The callee's body or closure set decides what the call throws (`callee_throws`).
    Callee,
    /// The row may throw any kind: an effect the solve does not resolve, or none at all.
    Any,
}

/// Classifies the effect of a call row. `None` is an unsolved row, which may throw any kind.
fn call_throws(effect: Option<Effect>) -> CallThrows {
    let Some(effect) = effect else {
        return CallThrows::Any;
    };
    match effect {
        Effect::Pack(_) | Effect::PendingCall => CallThrows::Pending,
        Effect::Abrupt(raised) => CallThrows::Raised(raised),
        Effect::Assert { message, .. } => CallThrows::Assert(message.map_or(Raised::Text, Raised::Value)),
        Effect::Line | Effect::Input(_) | Effect::Clock | Effect::TimeValue => CallThrows::Host,
        Effect::TextNumber(_) | Effect::Concatenate(_) => CallThrows::Host,
        Effect::FreshView(_) | Effect::LocalBytes { .. } | Effect::LocalElement(_) | Effect::Constant(_) => {
            CallThrows::Normal
        }
        Effect::Math { .. } | Effect::Choice(_) | Effect::ParseNumber { .. } | Effect::NumberOr { .. } => {
            CallThrows::Normal
        }
        Effect::Sum(_) | Effect::Recognize { .. } | Effect::Alias(_) => CallThrows::Normal,
        Effect::ReturnWindow { .. } => CallThrows::Normal,
        Effect::Virtual | Effect::TakeFirst(_) | Effect::Literal(_) => CallThrows::Normal,
        Effect::Callee(_) | Effect::Direct(_) => CallThrows::Callee,
        Effect::TimeRecord(_) | Effect::Align(_) | Effect::Trips(_) | Effect::Branch(_) | Effect::Predicate(_) => {
            CallThrows::Any
        }
        Effect::Call(..) | Effect::SuperCall(_) | Effect::Super(_) | Effect::SuperError(_) => CallThrows::Any,
        Effect::EmptyRecord(_) | Effect::Open(_) | Effect::Environment { .. } | Effect::Field { .. } => CallThrows::Any,
        Effect::Allocated(_) | Effect::Element { .. } => CallThrows::Any,
    }
}

impl Flow<'_> {
    /// Joins what the call at `pc` throws out of this block: what its callee throws out of itself, or the host edge's
    /// declared throws (`host_throws`), and the TypeError of a failed edge test (`escape_edge_test`). A host
    /// edge's row completes normally, so only its declaration says what it throws.
    pub(super) fn escape_callee(&mut self, block: usize, pc: usize, call: bool) {
        if !call {
            return;
        }
        let effect = self.effect_at(pc);
        match call_throws(effect) {
            CallThrows::Pending | CallThrows::Normal => {}
            CallThrows::Host => {
                if let Some(declared) = effect.and_then(crate::staged::thrown::host_throws) {
                    if !declared.is_empty() {
                        self.escape_kinds(block, Slot::ANY, declared);
                    }
                }
            }
            CallThrows::Raised(raised) => {
                let thrown = self.raised_slot(pc, raised);
                let kinds = self.raised_kinds(pc, raised);
                self.escape_kinds(block, thrown, kinds);
            }
            CallThrows::Assert(raised) => {
                let kinds = self.raised_kinds(pc, raised);
                self.escape_kinds(block, Slot::ANY, kinds);
            }
            CallThrows::Callee | CallThrows::Any => {
                let (thrown, kinds) = self.callee_throws(pc);
                self.escape_kinds(block, thrown, kinds);
                self.escape_edge_test(block, pc);
            }
        }
    }

    /// The value and kinds a call at `pc` throws out of its callee: the callee body's exits where the solve names one,
    /// else `callee_set_kinds` over the closure set, else any value of any kind.
    fn callee_throws(&self, pc: usize) -> (Slot, Caught) {
        match (self.program.as_ref(), self.callee_body(pc)) {
            (Some((_, _, calls)), Some(body)) => {
                (calls.abrupt[body as usize], calls.abrupt_kinds[body as usize])
            }
            (Some(_), None) => (Slot::ANY, self.callee_set_kinds(pc)),
            (None, _) => (Slot::ANY, Caught::ALL),
        }
    }

    /// The kinds a call at `pc` throws where its callee is a host operation or a set of closures the solve names all of
    /// (`Effect::Callee`): the operation's row throws (`host_kinds`), else the join of the kinds of each closure body.
    /// Every other callee may throw any kind.
    fn callee_set_kinds(&self, pc: usize) -> Caught {
        match self.effect_at(pc) {
            Some(Effect::Callee(slot)) => self
                .host_kinds(slot)
                .or_else(|| self.closure_kinds(slot))
                .unwrap_or(Caught::ALL),
            _ => Caught::ALL,
        }
    }

    /// The kinds a call of `slot` throws where the solve names it a host operation (`host_value`): what its row throws
    /// (`HostRow::throws`). `None` for any other host value, or for a value the solve does not name.
    fn host_kinds(&self, slot: Slot) -> Option<Caught> {
        let stage = self.stage.borrow();
        match stage.host_value(slot)? {
            HostObject::Operation(_, row) => Some(row.throws()),
            HostObject::Globals
            | HostObject::Library(_)
            | HostObject::Console
            | HostObject::ConsoleLog
            | HostObject::Process
            | HostObject::Arguments
            | HostObject::ArgumentSlice { .. }
            | HostObject::ScriptArguments => None,
        }
    }

    /// The join of `calls.abrupt_kinds` over the bodies of the closures `slot` names, where the solve names them all:
    /// every site is a closure and the value holds no other kind of record (`closures`, `records`). `None` otherwise.
    fn closure_kinds(&self, slot: Slot) -> Option<Caught> {
        let (_, _, calls) = self.program.as_ref()?;
        let stage = self.stage.borrow();
        let functions = crate::staged::abstract_program::closures(&stage, slot)?;
        if functions.is_empty() || !crate::staged::abstract_objects::records(&stage, slot) {
            return None;
        }
        let kinds = calls
            .abrupt_kinds
            .iter()
            .enumerate()
            .filter(|(body, _)| functions.contains(&calls.source(*body as u32)))
            .fold(Caught::NONE, |kinds, (_, &body)| kinds.join(body));
        Some(kinds)
    }

    /// The kinds a raise at `pc` of `raised` throws: the kinds of the value its register holds before the row, the
    /// assertion text's kind, or the kind nil has (`Other`). A register the solve does not type raises every kind.
    fn raised_kinds(&self, pc: usize, raised: Raised) -> Caught {
        let register = match raised {
            Raised::Text => return Caught::of(Thrown::Text),
            Raised::Nil => return Caught::of(Thrown::Nil),
            Raised::Value(register) => register,
        };
        let slot = self.before.get(pc).and_then(Option::as_ref).map(|row| row.slots[register.index()]);
        slot.map_or(Caught::ALL, |slot| crate::staged::thrown::raised(&self.stage.borrow(), slot))
    }

    /// Joins the TypeError a failed edge test of the call at `pc` raises into this block: the type-error edge throws an
    /// Error record (`quench_type_error`), so the test's kind is `ErrorRecord`. The solve tests the call only where its
    /// argument may fail the declared type (`EdgeCheck`, recorded for this body by `realize_effect`), and such a test is
    /// never `Holds`. The thrown value is an object, which the solve does not type further.
    fn escape_edge_test(&mut self, block: usize, pc: usize) {
        let Some((_, _, calls)) = self.program.as_ref() else {
            return;
        };
        if !calls.tests_edge(self.entry.at.0, pc) {
            return;
        }
        let record = Slot::of_type(crate::typed_ir::Type::language(crate::ValueType::Object));
        self.escape_kinds(block, record, Caught::of(Thrown::ErrorRecord));
    }

    /// Joins what the row at `pc` of `control` throws out of this function: the value a throw raises, or the kinds of
    /// the value an always-raising row throws (`Effect::Abrupt`), whose slot `raised_slot` names.
    pub(super) fn escapes(&mut self, block: usize, pc: usize, frame: &AbstractFrame, control: Option<AbstractControl>) {
        if let Some(AbstractControl::Raise(register)) = control {
            self.escape(block, frame.slot(register));
        }
        if let Some(Effect::Abrupt(raised)) = frame.effect {
            let kinds = self.raised_kinds(pc, raised);
            let thrown = self.raised_slot(pc, raised);
            self.escape_kinds(block, thrown, kinds);
        }
    }

    /// The value an always-raising row throws: the slot its message register held before the row (`Raised::Value`),
    /// or the typed text or nil `assert` and `error` raise without one. Unknown only where no snapshot exists.
    fn raised_slot(&self, pc: usize, raised: Raised) -> Slot {
        match raised {
            Raised::Text => Slot::of_type(crate::typed_ir::Type::language(crate::ValueType::String)),
            Raised::Nil => crate::staged::abstract_objects::undefined(),
            Raised::Value(register) => self
                .before
                .get(pc)
                .and_then(Option::as_ref)
                .map_or(Slot::ANY, |row| row.slots[register.index()]),
        }
    }

    /// Joins the raise of `thrown`, whose kinds are those `Caught::raised` names, into this block (`escape_kinds`).
    fn escape(&mut self, block: usize, thrown: Slot) {
        let kinds = raised(self.stage.get_mut(), thrown);
        self.escape_kinds(block, thrown, kinds);
    }

    /// Joins `thrown`, of the kinds `kinds`, into what this function throws out of itself, unless a handler of `block`
    /// catches it, in which case it joins what the block's handlers bind (`Flow::caught`, `Flow::caught_kinds`).
    fn escape_kinds(&mut self, block: usize, thrown: Slot, kinds: Caught) {
        if self.handled.contains(block) {
            if self.owner().is_none() {
                self.stage.get_mut().release([thrown]);
            }
            self.caught[block] = self.caught[block].join(self.stage.get_mut(), thrown);
            self.caught_kinds[block] = self.caught_kinds[block].join(kinds);
        } else {
            self.thrown = self.thrown.join(self.stage.get_mut(), thrown);
            self.thrown_kinds = self.thrown_kinds.join(kinds);
        }
    }

    /// The kind each handler binds: the join of the kinds of the raises of every block whose handler edges enter it,
    /// keyed by the handler's target pc (`Solved::caught`). Solve-time only: read once when a solve ends.
    #[cold]
    pub(super) fn caught_targets(&self) -> Vec<(u32, Caught)> {
        let mut targets: Vec<(u32, Caught)> = Vec::new();
        for (block, &kind) in self.caught_kinds.iter().enumerate() {
            if kind.is_empty() {
                continue;
            }
            let handlers = self.blocks.targets[block]
                .iter()
                .zip(&self.blocks.kinds[block])
                .filter(|(_, kind)| **kind == ControlEdge::Handler)
                .map(|(&target, _)| target);
            for target in handlers {
                let at = self.blocks.ranges[target].start as u32;
                match targets.iter().position(|(pc, _)| *pc == at) {
                    Some(slot) => targets[slot].1 = targets[slot].1.join(kind),
                    None => targets.push((at, kind)),
                }
            }
        }
        targets
    }
}

/// The per-block escape tables of a function: which blocks have a handler edge, and empty slots
/// for what each block's handlers bind and the kinds of what reaches them.
pub(super) fn escape_tables(blocks: &Blocks) -> (BitSet, Vec<Slot>, Vec<Caught>) {
    let count = blocks.ranges.len();
    let handled = BitSet::from_fn(count, |block| {
        blocks.targets[block]
            .iter()
            .zip(&blocks.kinds[block])
            .any(|(_, kind)| *kind == ControlEdge::Handler)
    });
    (
        handled,
        vec![Slot::UNSET; count],
        vec![Caught::NONE; count],
    )
}
