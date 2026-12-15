//! One register's decided facts before one row, answered by the solve once. The lowering reads a register through its
//! home, its absent word and its object test; each of those is a question of the same slot, so `Proofs::register_facts`
//! asks them together, and the lowering keeps the record for the whole read instead of asking the solve again.
use super::{HeldClass, Proofs, RepResult};
use crate::bytecode::Register;
use crate::staged::closed_numbers::Absent;

/// The facts a register holds before one row. Sealed: only `Proofs::register_facts` builds one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegisterFacts {
    class: Option<HeldClass>,
    unproven: bool,
    absent: Option<Absent>,
    object: bool,
    rep: RepResult,
}

impl RegisterFacts {
    /// The representation the register holds before the row (`Proofs::rep_at`): the proof a read or an edge test takes,
    /// `Ok(None)` where no path reaches the row.
    pub fn rep(&self) -> RepResult {
        self.rep
    }

    /// The class of the value the register holds; `None` where no path reaches the row.
    pub fn class(&self) -> Option<HeldClass> {
        self.class
    }

    /// Whether the register may lack an address while no representation proof gives it a word (`Proofs::word_unproven`).
    pub fn unproven(&self) -> bool {
        self.unproven
    }

    /// The absent word the register holds whole: `undefined`'s or `null`'s (`Proofs::held_absent`).
    pub fn absent(&self) -> Option<Absent> {
        self.absent
    }

    /// Whether the register holds an object or function value (`Proofs::object_valued`).
    pub fn object(&self) -> bool {
        self.object
    }
}

impl Proofs<'_> {
    /// The facts register `register` holds before row `pc` of `function`, each asked of the solve once.
    pub fn register_facts(&self, function: u32, pc: usize, register: Register) -> RegisterFacts {
        RegisterFacts {
            class: self.held_class(function, pc, register),
            unproven: self.word_unproven(function, pc, register),
            absent: self.held_absent(function, pc, register),
            object: self.object_valued(function, pc, register),
            rep: self.rep_at(function, pc, register),
        }
    }
}
