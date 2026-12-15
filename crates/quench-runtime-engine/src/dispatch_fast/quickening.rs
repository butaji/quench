//! Quickening: the interpreter's online projection (`Concrete`) of a site's `Specialization`. A site's edge
//! observes a fact (`Specializations::observe`, the shared `quench_rows::specialization::observe` over the VM's one
//! registry);
//! the form it quickens to is the memo's entry for `guard(fact, leaf)` (`Specializations::install`), which
//! `specialize` builds from this projection: the row whose image is that combinator (`RowKind::quickened_leaf`).
//! Every quickened-form choice (operator forms, field-site forms) goes through `SiteEdge::quicken`.

use quench_rows::binding::spaces;
use quench_rows::ShapeId;

use quench_rows::lifecycle::{Subject, specialize};
use quench_rows::snapshot::Snapshot;
use quench_rows::projection::Facts;
use quench_rows::specialization::{Observation, Observed, SiteFact};
use quench_rows::snapshot::ProvenFact;
use quench_edge::ShapeId;
use quench_rows::{Combinator, Dep, Global, GuardedLeaf, Program, Projection, Region, RowRef, Tier};
use quench_runtime::vm::engine_types::{Ip, LaneContext, LaneRow};
use quench_runtime::vm::{Rests, Vm};
use quench_runtime::vm::specializations::Specializations;
use std::cell::RefCell;
use std::rc::Rc;

pub(super) use quench_runtime::staged::region_facts::{OPERAND_KINDS, PROGRAM_TEXT};
/// What a storage form a site saw in a receiver's layout rests on: the layouts' forms.
pub(super) const LAYOUT_FORMS: Dep = Dep::global(Global::LayoutForms);
/// What a site's operand feedback (the kinds its int32 row declined) rests on: the feedback byte, which only gains bits.
pub(crate) use quench_runtime::vm::specializations::OPERAND_FEEDBACK;

/// Where the accumulator field sits in a leaf's form, above its site byte (`RowKind::quickened_leaf`).
const ACC_SHIFT: u32 = u8::BITS;
/// A leaf's operand byte where its opcode takes no operator (a field form).
pub(super) const NO_OPERATOR: u8 = 0;

/// The interpreter checks exactly one indexed candidate against the proof on a memo miss. A structural candidate
/// (`quicken_decoded`) names its leaf by `claim`, since no image of a row not chosen by a fact names one.
pub(super) struct Quickening {
    candidate: LaneRow,
    claim: Option<GuardedLeaf>,
}
quench_runtime::projection!(Quickening => Concrete);

/// No listed form is that combinator, or its fact is not the one the edge proved.
pub(super) struct NoForm;

/// The edge where a function's sites are observed and quickened: the VM's specializations stamp what they prove and
/// install the rows they quicken to, each borrowed for one observation or install.
#[derive(Clone, Copy)]
pub(super) struct SiteEdge<'s> {
    specializations: &'s RefCell<Specializations>,
    function: u32,
}

impl<'s> SiteEdge<'s> {
    pub(super) fn new(specializations: &'s RefCell<Specializations>, function: u32) -> Self {
        Self { specializations, function }
    }

    /// The specialization of the site at `pc` to `fact`, where what it saw (`seen`) has it, resting on `dependency`.
    pub(super) fn observe(self, pc: usize, dependency: Dep, fact: SiteFact, seen: Observed) -> Option<Observation> {
        let site = quench_runtime::vm::specializations::instr_site(self.function, pc)?;
        self.specializations.borrow().observe(site, dependency, (fact, seen))
    }

    /// The candidate that `observation` quickens opcode `op` to: the memo's entry for
    /// `guard(fact, leaf(op, acc, operand))` at accumulator field `acc` and leaf operand byte `operand` (an operator,
    /// or `NO_OPERATOR`).
    pub(super) fn quicken(
        self,
        candidate: LaneRow,
        (op, acc, operand): (u16, u8, u8),
        observation: &Observation,
    ) -> Option<LaneRow> {
        let leaf = RowRef::new(op, u16::from(acc) << ACC_SHIFT | u16::from(operand));
        self.specializations.borrow_mut().install(&observation.specialization(), leaf, |request, snapshot| {
            specialize(request, snapshot, &mut Quickening { candidate, claim: None })
        })
    }

    /// The candidate a structural row quickens opcode `op` to at `pc` (`candidate`, the row of that leaf alone,
    /// e.g. a row whose operator is its own): the memo's entry for `guard(SiteFact::Decoded, leaf(op, acc, operand))`,
    /// resting on the program text the function was decoded from (`PROGRAM_TEXT`), so only a program change retires it.
    pub(super) fn quicken_decoded(
        self,
        pc: usize,
        candidate: LaneRow,
        (op, acc, operand): (u16, u8, u8),
    ) -> Option<LaneRow> {
        let observation = self.observe(pc, PROGRAM_TEXT, SiteFact::Decoded, Observed::Decoded)?;
        let fact = SiteFact::Decoded.id()?;
        let leaf = RowRef::new(op, u16::from(acc) << ACC_SHIFT | u16::from(operand));
        let claim = GuardedLeaf { fact, leaf };
        self.specializations.borrow_mut().install(&observation.specialization(), leaf, |request, snapshot| {
            specialize(request, snapshot, &mut Quickening { candidate, claim: Some(claim) })
        })
    }
}

impl Projection for Quickening {
    type Program = Program;
    const TIER: Tier = Tier::Interp;
    type Residual = LaneRow;
    type Refusal = NoForm;

    fn project(&mut self, rows: &Combinator, facts: &impl Facts) -> Result<LaneRow, NoForm> {
        self.select(rows.guarded_leaf().ok_or(NoForm)?, facts)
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

impl Subject<Quickening> for GuardedLeaf {
    fn project_on(&self, target: &mut Quickening, snapshot: &Snapshot) -> Result<LaneRow, NoForm> {
        target.select(*self, snapshot)
    }
}

impl Quickening {
    fn select(&self, request: GuardedLeaf, facts: &impl Facts) -> Result<LaneRow, NoForm> {
        let fact = SiteFact::from_id(request.fact).ok_or(NoForm)?;
        if !facts.holds(ProvenFact::Site(fact)) {
            return Err(NoForm);
        }
        let leaf = self.claim.or_else(|| self.candidate.kind().quickened_leaf());
        (leaf == Some(request)).then_some(self.candidate).ok_or(NoForm)
    }
}

/// A field site's picker edge: the edge its record's function is observed at, and the record's pc.
#[derive(Clone, Copy)]
pub(super) struct FieldSite {
    cx: *mut LaneContext,
    pc: usize,
}

impl FieldSite {
    /// Whether the site's program keys its tables by value (`KeyRule::TypedValue`), read from the running context.
    pub(super) fn typed(self) -> bool {
        // SAFETY: the running context's program is live for the run.
        unsafe { (*(*self.cx).code).key_rule == quench_runtime::bytecode::KeyRule::TypedValue }
    }

    /// A leaf runs without pushing a frame. Its caller still tops the stack, and a nested
    /// activation can itself run while the leaf is set. Only publish a hint if retirement can reach
    /// the record through its owning function. Extra inlined views have no such address.
    fn hint_owner(self) -> Option<u32> {
        // SAFETY: the running context keeps the program's views and any active leaf target live.
        let cx = unsafe { &*self.cx };
        let owns = |function: u32| {
            // SAFETY: the program's views live for the lane run.
            unsafe { &*cx.views }
                .get(function as usize)
                .and_then(super::program_store::derived_lane_view)
                .is_some_and(|view| view.records() == cx.base)
        };
        if !cx.leaf.call.is_null() {
            // SAFETY: a running leaf retains its resolved target until materialization or return.
            let function = unsafe { (*cx.leaf.target).function };
            if owns(function) {
                return Some(function);
            }
        }
        let function = super::running_function_in_lane(self.cx);
        owns(function).then_some(function)
    }

    /// Publishes the site's shape fact (`SiteFact::Shape`) at receiver `shape`: the fact resting on `Dep::shape`,
    /// which the registry retires with the shape. `false` where the edge refuses it or the stamp is stale.
    pub(super) fn publish_shape(self, shape: ShapeId) -> bool {
        self.publish(Dep::shape(shape), SiteFact::Shape(shape), Observed::Shape(shape))
    }

    /// Publishes the site's target fact (`SiteFact::Target`) naming hint entry `index`, for a hint whose encoding is
    /// no shape (`INHERITED_HINT`, `HOLDER_HINT`, ...). It rests on `dependency`: the prototype shape the hint read
    /// through (`Dep::prototype`), or the program text for a hint that reads none.
    pub(super) fn publish_target(self, index: u32, dependency: Dep) -> bool {
        self.publish(dependency, SiteFact::Target(index), Observed::Target(index))
    }

    /// Makes the record's hint a dependent of the prototype `dependency` names (`Dep::prototype`): a write to it
    /// resets this record to a generic hint (`RecordHint`), at the write. A hint that reads no prototype needs none.
    pub(super) fn subscribe_hint(self, dependency: Dep) -> bool {
        if dependency.space() != spaces::PROTOTYPE {
            return true;
        }
        self.record_hint().is_some_and(|hint| subscribe_prototype_hint(dependency.index(), &hint))
    }

    /// Makes the record's hint a dependent of the subjects `rests` names (`Vm::hold_rests`), so a write to any of them
    /// resets the record to its generic hint, as `subscribe_hint` does for one prototype shape. `false` where the record's
    /// view is not the one retirement reaches, or a reader table is full.
    pub(super) fn subscribe_rests(self, vm: &mut Vm, rests: Rests) -> bool {
        self.record_hint().is_some_and(|hint| vm.hold_rests(rests, &hint))
    }

    /// The record's dependent (`LaneView::record_hint`), where the record's view is one retirement reaches.
    fn record_hint(self) -> Option<Rc<dyn DependentCode>> {
        let function = self.hint_owner()?;
        // SAFETY: the running context keeps the program's views live for the lane run.
        let views = unsafe { &*(*self.cx).views };
        let view = views.get(function as usize).and_then(super::program_store::derived_lane_view)?;
        let hint: Rc<dyn DependentCode> = view.record_hint(self.pc as u32);
        Some(hint)
    }

    /// The view that owns the record, which holds its baked arms (`LaneView::baked_arms`); `None` where `hint_owner`
    /// names none.
    pub(super) fn view<'a>(self) -> Option<&'a quench_runtime::vm::engine_types::LaneView> {
        let function = self.hint_owner()?;
        // SAFETY: the running context keeps the program's views live for the lane run.
        let views = unsafe { &*(*self.cx).views };
        views.get(function as usize).and_then(super::program_store::derived_lane_view)
    }

    /// Registers the record's baked answer with its view (`LaneView::bake_hint`): a reset of its hint takes the record
    /// to `unheld`. `false` where the record's view is not the one retirement reaches (`hint_owner`).
    pub(super) fn bake_hint(self, unheld: LaneRow) -> bool {
        let Some(function) = self.hint_owner() else {
            return false;
        };
        // SAFETY: the running context keeps the program's views live for the lane run.
        let views = unsafe { &*(*self.cx).views };
        let Some(view) = views.get(function as usize).and_then(super::program_store::derived_lane_view) else {
            return false;
        };
        view.bake_hint(self.pc as u32, unheld);
        true
    }

    fn publish(self, dependency: Dep, fact: SiteFact, seen: Observed) -> bool {
        // SAFETY: the context's VM outlives the lane run.
        let vm = unsafe { &*(*self.cx).vm };
        let Some(function) = self.hint_owner() else {
            return false;
        };
        let edge = SiteEdge::new(vm.specializations(), function);
        let Some(observation) = edge.observe(self.pc, dependency, fact, seen) else {
            return false;
        };
        vm.specializations().borrow_mut().publish_fact(&observation.specialization())
    }
}

/// The field site of the record at `ip` of the running lane's function (`cx`): its pc from the view's first record.
pub(super) fn field_site_at(cx: *mut LaneContext, ip: Ip) -> FieldSite {
    // SAFETY: `ip` is a record of the view `base` begins (the running lane's: a row reads `base` before any native
    // run moves it).
    FieldSite { cx, pc: unsafe { ip.offset_from_unsigned((*cx).base) } }
}

/// The candidate that field site `at` quickens opcode `op` to at storage form `site`: the fact `at` saw
/// (`SiteFact::Form`) rests on `dependency`. `None` where the edge refuses it or no such form exists.
pub(super) fn quicken_site(
    at: FieldSite,
    candidate: LaneRow,
    op: u16,
    site: u8,
    dependency: Dep,
) -> Option<LaneRow> {
    let form = u16::from(site);
    let fact = SiteFact::Form(form);
    // SAFETY: the context's VM outlives the lane run.
    let vm = unsafe { &*(*at.cx).vm };
    let edge = SiteEdge::new(vm.specializations(), super::running_function_in_lane(at.cx));
    let observation = edge.observe(at.pc, dependency, fact, Observed::Form(form))?;
    edge.quicken(candidate, (op, super::ACC_NONE, NO_OPERATOR), &observation)
}
