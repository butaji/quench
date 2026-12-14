//! Quickening: the interpreter's online projection (`Concrete`) of a site's `Specialization`. A site's edge
//! observes a fact (`SiteEdge::observe`, the shared `quench_rows::specialization::observe` over the heap's one
//! registry); the form it quickens to is the row whose image is `guard(fact, leaf)` (`RowKind::quickened`).
//! Every quickened-form choice (operator forms, field-site forms) goes through `quicken`; no picker names a row.

use quench_rows::projection::Facts;
use quench_rows::region::Instr;
use quench_rows::specialization::{Observed, SiteFact, Specialization, observe};
use quench_rows::{Combinator, Dep, Edge, FunctionId, Program, Projection, Region, RowRef, Tier};
use quench_runtime::vm::engine_types::{Ip, LaneContext, LaneRow};
use quench_runtime::vm::tier_queries::HeapReads;

/// What a fact read from the program text rests on: it never changes.
pub(super) const PROGRAM_TEXT: Dep = Dep::new(0);
/// What a form the solver's speculative operand kinds chose rests on (`IntKinds`, `BindingTime::Stable`).
pub(super) const OPERAND_KINDS: Dep = Dep::new(1);
/// What a storage form a site saw in a receiver's layout rests on: the layouts' forms.
pub(super) const LAYOUT_FORMS: Dep = Dep::new(2);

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

/// The edge where a function's sites are observed: the heap's registry stamps what they prove.
#[derive(Clone, Copy)]
pub(super) struct SiteEdge<'heap> {
    reads: HeapReads<'heap>,
    function: FunctionId,
}

impl<'heap> SiteEdge<'heap> {
    pub(super) fn new(reads: HeapReads<'heap>, function: u32) -> Self {
        Self { reads, function: FunctionId(function) }
    }

    /// The specialization of the site at `pc` to `fact`, where what it saw (`seen`) has it, resting on `dependency`.
    pub(super) fn observe(self, pc: usize, dependency: Dep, fact: SiteFact, seen: Observed) -> Option<Specialization> {
        let site = Instr { function: self.function, pc: u32::try_from(pc).ok()? };
        Edge::scope(|edge| observe(edge, self.reads.specializations(), site, dependency, fact, &seen))
    }
}

/// The facts a specialization proves: its own, by id.
struct Proved<'s>(&'s Specialization);

impl Facts for Proved<'_> {
    fn holds(&self, fact: u32) -> bool {
        self.0.proof().fact() == fact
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

/// The form of `forms` that `specialization` quickens opcode `op` to: `guard(fact, leaf(op, acc, operand))` at
/// accumulator field `acc` and leaf operand byte `operand` (an operator, or `NO_OPERATOR`).
pub(super) fn quicken(
    forms: &'static [LaneRow],
    (op, acc, operand): (u16, u8, u8),
    specialization: &Specialization,
) -> Option<LaneRow> {
    let leaf = RowRef::new(op, u16::from(acc) << ACC_SHIFT | u16::from(operand));
    let request = Combinator::guard(specialization.proof().fact(), Combinator::leaf(leaf));
    Quickening { forms }.project(&request, &Proved(specialization)).ok()
}

/// The edge of the record at `ip` of `view`, a running lane's: the site a row's miss observes, and its pc.
pub(super) fn record_edge<'heap>(
    reads: HeapReads<'heap>,
    view: &quench_runtime::vm::engine_types::LaneView,
    ip: Ip,
) -> (SiteEdge<'heap>, usize) {
    // SAFETY: `ip` is a record of `view` (the running lane's).
    let pc = unsafe { ip.offset_from(view.records.base()) } as usize;
    (SiteEdge::new(reads, view.function), pc)
}

/// A field site's picker edge: the edge its record's function is observed at, and the record's pc.
#[derive(Clone, Copy)]
pub(super) struct FieldSite<'heap> {
    edge: SiteEdge<'heap>,
    pc: usize,
}

/// The field site of the record at `ip` of the running lane's function (`cx`), whose view the program keeps.
pub(super) fn field_site_at<'heap>(cx: *mut LaneContext, ip: Ip) -> FieldSite<'heap> {
    // SAFETY: the context's views and VM outlive the lane run, and the running function's records run from its view.
    let view = unsafe { &*(*cx).views }
        .get(super::running_function_in_lane(cx) as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
        .expect("the running function's lane view");
    let (edge, pc) = record_edge(unsafe { &*(*cx).vm }.heap_reads(), view, ip);
    FieldSite { edge, pc }
}

/// The form of `forms` that field site `at` quickens opcode `op` to at storage form `site`: the fact `at` saw
/// (`SiteFact::Form`) rests on `dependency`. `None` where the edge refuses it or no such form exists.
pub(super) fn quicken_site(
    at: FieldSite<'_>,
    forms: &'static [LaneRow],
    op: u16,
    site: u8,
    dependency: Dep,
) -> Option<LaneRow> {
    let form = u16::from(site);
    let fact = SiteFact::Form(form);
    let specialization = at.edge.observe(at.pc, dependency, fact, Observed::Form(form))?;
    quicken(forms, (op, super::ACC_NONE, NO_OPERATOR), &specialization)
}
