//! One register's decided facts at its read in one row, answered by the solve once. The lowering reads a register through its
//! home, its absent word and its object test; each of those is a question of the same slot, so `Proofs::register_facts`
//! asks them together, and the lowering keeps the record for the whole read instead of asking the solve again.
use super::{ClosedRep, HeldClass, Proofs, Type, ValueType, held_class_of, rep_of_slot, tagged_number};
use quench_edge::Lattice;
use crate::bytecode::Register;
use crate::staged::closed_numbers::Absent;

/// The facts a register holds before one row. Sealed: only `Proofs::register_facts` builds one.
#[must_use]
#[derive(Debug, PartialEq)]
pub struct RegisterFacts {
    class: Option<HeldClass>,
    unproven: bool,
    absent: Option<Absent>,
    object: bool,
}

impl RegisterFacts {
    /// The class of the value the register holds; `None` where no path reaches the row.
    pub fn class(&self) -> Option<HeldClass> {
        self.class
    }

    /// Whether the register may lack an address while no representation proof gives it a word.
    pub fn unproven(&self) -> bool {
        self.unproven
    }

    /// The absent word the register holds whole: `undefined`'s or `null`'s.
    pub fn absent(&self) -> Option<Absent> {
        self.absent
    }

    /// Whether the register holds an object or function value.
    pub fn object(&self) -> bool {
        self.object
    }
}

impl Proofs<'_> {
    /// The facts at the read of `register` in row `pc` of `function`, each asked of the solve once.
    pub fn register_facts(&self, function: u32, pc: usize, register: Register) -> RegisterFacts {
        let Some(slot) = self.before(function, pc).and_then(|row| row.read_slot(register)) else {
            return RegisterFacts { class: None, unproven: false, absent: None, object: false };
        };
        let absent = match slot.value.word.as_constant() {
            Some(_) if slot.ty == Type::language(ValueType::Undefined) => Some(Absent::Undefined),
            Some(_) if slot.ty == Type::language(ValueType::Null) => Some(Absent::Null),
            _ => None,
        };
        let objects = Type::language(ValueType::Object).join(Type::language(ValueType::Function));
        RegisterFacts {
            class: Some(if tagged_number(self.stage, slot) { HeldClass::Tagged } else { held_class_of(slot) }),
            unproven: self.stage.may_lack_address(slot) && !matches!(rep_of_slot(self.stage, slot), Ok(Some(ClosedRep::Word))),
            absent,
            object: slot.ty != Type::NEVER && slot.ty.is_subtype(objects),
        }
    }
}
