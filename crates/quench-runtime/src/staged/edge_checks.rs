//! TypeScript declared parameter types as facts of a closed solve. A declared type is no proof (TypeScript is
//! unsound), so each call edge into a declared parameter is decided here: an argument the declaration already holds
//! for is proven, one disjoint from it narrows nothing, and one that overlaps it is met with it and recorded as an
//! `EdgeCheck`. The check is the one test of the argument a lowering may emit, and only the solve makes one.

use super::abstract_frame::Slot;
use super::abstract_program::Calls;
use super::program_set::ProgramSet;
use crate::typed_ir::{ANY_LANGUAGES, Type};

/// A test the lowering must make of argument `argument` of the call at `pc` in function `caller`: the argument must
/// hold one of the language types of `declared`, the parameter's TypeScript type. Sealed: the fields are private and
/// only `parameter_entry` constructs one, so a lowering reads the tests the solve proved it needs and no others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeCheck {
    caller: u32,
    pc: u32,
    argument: u16,
    declared: Type,
}

impl EdgeCheck {
    /// The global function whose call this tests.
    pub fn caller(&self) -> u32 {
        self.caller
    }

    /// The pc of the call in `caller`.
    pub fn pc(&self) -> u32 {
        self.pc
    }

    /// The argument index the test reads.
    pub fn argument(&self) -> u16 {
        self.argument
    }

    /// The declared type the argument must hold.
    pub fn declared(&self) -> Type {
        self.declared
    }
}

/// How an argument's type stands to a declared language set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Relation {
    /// Every value of the argument holds a declared language type: the edge proves the declaration.
    Proven,
    /// No value of the argument holds one: the declaration narrows nothing, and nothing is tested.
    Disjoint,
    /// Some values hold a declared type and some do not: the callee enters with `met`, and the call is tested.
    Overlap { met: Type },
}

/// The relation of `argument` to the declared language set `bits`. `retain_languages` is the meet of a type with a
/// language set, so the argument is proven exactly where the meet leaves it unchanged.
fn relation(argument: Type, bits: u16) -> Relation {
    let met = argument.retain_languages(bits);
    if met == argument {
        Relation::Proven
    } else if met == Type::NEVER {
        Relation::Disjoint
    } else {
        Relation::Overlap { met }
    }
}

/// The declared language set of parameter `parameter` of function `global`, where it names a closed, non-empty set.
fn declared_bits(set: &ProgramSet<'_>, global: u32, parameter: u16) -> Option<u16> {
    let bits = *set.record(global).declared_parameters().get(usize::from(parameter))?;
    (bits != ANY_LANGUAGES && bits != 0).then_some(bits)
}

/// The entry value of parameter `parameter` of function `callee`, as the call edge `at` (the caller's body and pc)
/// passes `argument`. A proven or disjoint argument enters as passed. An overlapping one enters met with the declared
/// type, and the edge records the test that makes the meet hold.
pub(super) fn parameter_entry(
    calls: &mut Calls,
    set: &ProgramSet<'_>,
    callee: u32,
    (parameter, argument): (u16, Slot),
    at: (u32, u32),
) -> Slot {
    let Some(bits) = declared_bits(set, callee, parameter) else {
        return argument;
    };
    match relation(argument.ty, bits) {
        Relation::Proven | Relation::Disjoint => argument,
        Relation::Overlap { met } => {
            let declared = Type::languages(bits);
            let check = EdgeCheck {
                caller: calls.source(at.0),
                pc: at.1,
                argument: parameter,
                declared,
            };
            calls.record_edge_check(check);
            Slot { ty: met, ..argument }
        }
    }
}

impl Calls {
    /// Records `check` for the body being solved, once however many times its call row is realized.
    pub(super) fn record_edge_check(&mut self, check: EdgeCheck) {
        if !self.edges.contains(&check) {
            self.edges.push(check);
        }
    }

    /// The checks the body just solved recorded, which its `Solved` keeps (`Solved::edge_checks`).
    pub(super) fn take_edges(&mut self) -> Vec<EdgeCheck> {
        std::mem::take(&mut self.edges)
    }
}
