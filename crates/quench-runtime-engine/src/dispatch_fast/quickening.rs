//! Quickening: the interpreter's online projection (`Concrete`) of a quickened form. A site's edge proves a
//! fact; the form it requickens to is the row whose image is `guard(fact, leaf)` (`RowKind::quickened`).
//! Every quickened-form choice (operator forms, field-site forms) goes through `quicken`; no picker names a row.

use quench_rows::projection::Facts;
use quench_rows::{Combinator, Program, Projection, Region, RowRef, Tier};
use quench_runtime::vm::engine_types::LaneRow;

/// Where the accumulator field sits in a leaf's form, above its site byte (`RowKind::quickened`).
const ACC_SHIFT: u32 = u8::BITS;
/// A leaf's operand byte where its opcode takes no operator (a field form).
pub(super) const NO_OPERATOR: u8 = 0;

/// The interpreter's projection over the forms that exist: the rows a guard can project to.
pub(super) struct Quickening {
    forms: &'static [LaneRow],
}
quench_runtime::projection!(Quickening => Concrete);

/// No listed form is that combinator, or its fact is not the one the edge proved.
pub(super) struct NoForm;

/// The one fact a requicken edge just observed at its site.
struct SiteFact(u32);

impl Facts for SiteFact {
    fn holds(&self, fact: u32) -> bool {
        fact == self.0
    }
}

impl Projection for Quickening {
    const TIER: Tier = Tier::Interp;
    type Residual = LaneRow;
    type Refusal = NoForm;

    fn project(&mut self, rows: &Combinator, facts: &impl Facts) -> Result<LaneRow, NoForm> {
        let Combinator::Guard { fact, .. } = rows else {
            return Err(NoForm);
        };
        if !facts.holds(*fact) {
            return Err(NoForm);
        }
        self.forms
            .iter()
            .copied()
            .find(|row| row.kind().quickened().as_ref() == Some(rows))
            .ok_or(NoForm)
    }

    /// A region is the loop tiers' input: quickening projects one site.
    fn project_region(&mut self, _region: &Region, _facts: &impl Facts) -> Result<LaneRow, NoForm> {
        Err(NoForm)
    }

    /// A closed program is AOT's input: quickening projects one site.
    fn project_program(
        &mut self,
        _program: &Program,
        _facts: &impl Facts,
    ) -> Result<LaneRow, NoForm> {
        Err(NoForm)
    }
}

/// The form of `forms` that `guard(fact, leaf(op, acc, operand))` projects to, where the site's edge proved
/// `fact`: opcode `op` at accumulator field `acc` and leaf operand byte `operand` (an operator, or `NO_OPERATOR`).
pub(super) fn quicken(
    forms: &'static [LaneRow],
    op: u16,
    acc: u8,
    operand: u8,
    fact: u32,
) -> Option<LaneRow> {
    let leaf = RowRef::new(op, u16::from(acc) << ACC_SHIFT | u16::from(operand));
    Quickening { forms }
        .project(
            &Combinator::guard(fact, Combinator::leaf(leaf)),
            &SiteFact(fact),
        )
        .ok()
}
