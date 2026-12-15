//! The proof that a record keeps its fields in variables (`Placed::Register`) rather than in memory.
//!
//! Proof obligation, for a site `S` whose records are otherwise `Region` (made once per activation, no field holds a
//! reference, no value reaches past the activation):
//!
//! 1. Every row whose effect is `Effect::Field` and whose base names `S` names `S` alone (`[S]`), and the access's
//!    stored value does not name `S`. Every such field has a place (`placed`), so it keeps one representation: the
//!    join over its stores, which `Storage::of` checks.
//! 2. Every other row that reads a register holding `S` is a register copy (`Move`). Any other row, with any effect,
//!    refuses: a call argument, a comparison, a return, an element access, a host call, an unknown key, or a row with
//!    no effect at all. A row whose operands the renamer does not name refuses when any register holds `S`.
//!
//! Under these, every reference to `S`'s record is a copy of one register into another, or a field access by a known
//! atom of that one site, so no word of the record is ever read as an address. The driver then needs no memory for
//! it: each field is one variable of the activation.

use crate::bytecode::Atom;
use crate::staged::program_set::ProgramSet;
use crate::bytecode::unfold::read_registers;
use crate::bytecode::{Atom, WideInstruction};
use crate::staged::Allocation;
use crate::staged::abstract_flow::Solved;
use crate::staged::abstract_frame::{Access, Effect, Slot, Snapshot};
use crate::staged::abstract_stage::{Abstract, Site};
use crate::staged::solved_fold::{RowAt, fold_forward};
use quench_rows::RowRef;
use quench_rows::interpret::{M, Semantics};

/// Whether `allocation` makes an object whose words are only its fields: an empty object or a literal's.
pub(super) fn is_object(allocation: Allocation) -> bool {
    matches!(
        allocation,
        Allocation::Empty | Allocation::ObjectPair { .. } | Allocation::ObjectLiteral { .. }
    )
}

/// Whether every use of `site`'s records, in every solved row of the program, is one the proof above admits.
/// `placed(site, atom)` is whether the field `atom` of `site`'s records has a place in the storage.
pub(super) fn fields_only(
    set: &ProgramSet<'_>,
    stage: &Abstract,
    solved: &[Option<Solved>],
    site: Site,
    placed: &dyn Fn(Site, Atom) -> bool,
) -> bool {
    let keeps = Keeps { stage, site, placed };
    fold_forward(set, solved, &keeps, true)
}

/// The proof's rules 1 and 2 as a semantics over the fold's rows: the state holds while every row keeps `site`.
struct Keeps<'a> {
    stage: &'a Abstract,
    site: Site,
    placed: &'a dyn Fn(Site, Atom) -> bool,
}

impl<'a> Semantics for Keeps<'a> {
    type State = bool;
    type Event = RowAt<'a>;

    fn step(&self, _: RowRef, kept: bool, at: RowAt<'a>) -> M<bool> {
        M::pure(kept && self.keeps(&at))
    }
}

impl Keeps<'_> {
    /// Whether the row keeps `site`'s records in registers.
    fn keeps(&self, at: &RowAt<'_>) -> bool {
        let (instruction, _) = at.instruction.split_return();
        match at.effect {
            Some(Effect::Field { base, atom, access }) => {
                field_keeps(self.stage, self.site, self.placed, (base, atom), access, at.before)
            }
            _ if instruction.op().copies_register() => true,
            _ => !operand_holds(self.stage, self.site, instruction, at.before),
        }
    }
}

/// Rule 1: a field access keeps the record when, if its base may be `site`, the base names `site` alone with a placed
/// field, and the value it stores is not `site`'s record.
fn field_keeps(
    stage: &Abstract,
    site: Site,
    placed: &dyn Fn(Site, Atom) -> bool,
    (base, atom): (Slot, Atom),
    access: Access,
    row: &Snapshot,
) -> bool {
    let holds = |slot: Slot| stage.reachable_sites(slot.value).contains(&site);
    let stores_site = match access {
        Access::Read(..) => false,
        Access::Store(value) => holds(row.slots[value.index()]),
    };
    let base_keeps = !holds(base) || (*stage.sites(base.value) == [site] && placed(site, atom));
    base_keeps && !stores_site
}

/// Rule 2's test: whether an operand the row reads holds `site`'s record. An operand list the renamer refuses to name
/// is taken to hold it wherever any register does.
fn operand_holds(stage: &Abstract, site: Site, instruction: WideInstruction, row: &Snapshot) -> bool {
    let holds = |slot: Slot| stage.reachable_sites(slot.value).contains(&site);
    match read_registers(instruction) {
        Ok(registers) => registers.into_iter().any(|register| holds(row.slots[register.index()])),
        Err(_) => row.slots.iter().any(|&slot| holds(slot)),
    }
}
