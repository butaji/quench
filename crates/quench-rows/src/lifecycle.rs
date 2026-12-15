//! The specialization lifecycle, as types:
//!
//! - `specialize(program, snapshot, target)` projects the program on the target tier and mints a `Plan<Pending, _>`;
//! - `install(plan, admitted, registry)` checks every generation the plan rests on and mints an `Entry<Live, _>`, or `Stale`;
//! - `publish(residual, stamps, registry)` does the same for code a compiler published with its stamps, and no plan;
//! - `invalidate(change, registry)` bumps a dependency and reports the frames that rested on it.
//!
//! Plans and entries have private fields and no public constructor, so these functions are the only way to make
//! either. The projection side never sees the registry: `install` and `invalidate` take it as an argument.

use core::marker::PhantomData;
use std::borrow::Cow;

use crate::abstraction::Abstraction;
use crate::admission::Admitted;
use crate::binding::{Dep, Evidence, Generation, Stamp};
use crate::projection::Projection;
use crate::combinator::Combinator;
use crate::region::{Program, Region};
use crate::registry::{FrameId, Registry};
use crate::snapshot::Snapshot;

/// The state of a plan not yet installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pending;

/// The state of an entry the registry holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Live;

/// A memo has removed this frame from its live index.
#[derive(Debug)]
pub struct Retired;

/// A registry identity with a linear right to use it in the memo.
/// Only publication can create a live frame. Retirement consumes it.
#[derive(Debug)]
#[repr(transparent)]
pub struct Frame<S> {
    id: FrameId,
    state: PhantomData<S>,
}

impl Frame<Live> {
    fn retire(self) -> Frame<Retired> {
        Frame { id: self.id, state: PhantomData }
    }
}

/// A specialized residual awaiting installation, with the generations it rests on. Only `specialize` makes one.
///
/// ```compile_fail,E0451
/// use quench_rows::lifecycle::{Pending, Plan};
/// let _ = Plan::<Pending, u32> { residual: 1, stamps: Vec::new(), _state: std::marker::PhantomData };
/// ```
#[derive(Debug)]
pub struct Plan<S, R> {
    residual: R,
    stamps: Vec<Stamp>,
    _state: PhantomData<S>,
}

impl<R> Plan<Pending, R> {
    pub fn residual(&self) -> &R {
        &self.residual
    }
    pub fn stamps(&self) -> &[Stamp] {
        &self.stamps
    }
}

/// An installed residual: its frame in the registry and the generations it rests on. Only `install` makes one.
///
/// ```compile_fail,E0451
/// use quench_rows::lifecycle::{Entry, Live};
/// fn forge(entry: Entry<Live, u32>) -> Entry<Live, u32> {
///     Entry { residual: 1, ..entry }
/// }
/// ```
#[derive(Debug)]
pub struct Entry<S, R> {
    frame: Frame<S>,
    residual: R,
    evidence: Evidence,
}

impl<R> Entry<Live, R> {
    pub fn frame(&self) -> FrameId {
        self.frame.id
    }
    pub fn residual(&self) -> &R {
        &self.residual
    }
    pub fn stamps(&self) -> &[Stamp] {
        self.evidence.stamps()
    }
    pub(crate) fn retire(self) -> Entry<Retired, R> {
        Entry { frame: self.frame.retire(), residual: self.residual, evidence: self.evidence }
    }
}

impl<R> Entry<Retired, R> {
    /// Extracting code requires eviction from the live index.
    ///
    /// ```compile_fail,E0599
    /// use quench_rows::lifecycle::{Entry, Live};
    /// fn bypass_eviction(entry: Entry<Live, u32>) -> u32 {
    ///     entry.into_residual()
    /// }
    /// ```
    pub fn into_residual(self) -> R {
        self.residual
    }
}

/// Why `specialize` declined: data, never a fallback path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decline<R> {
    /// The target tier has no residual for the program: its refusal, which names the row or fact it could not project.
    Refused(R),
    /// The snapshot holds no static, stable value or proof: there is nothing to fold.
    NothingToSpecialize,
}

/// A plan whose recorded generations no longer hold: each changed dependency, with the generation it was recorded at
/// and the one it is at now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stale {
    pub changed: Vec<Changed>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Changed {
    pub dependency: Dep,
    pub recorded: Generation,
    pub current: Generation,
}

/// A dependency that changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub dependency: Dep,
}

/// What a change invalidated: the dependency's new generation and the live frames that rested on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AffectedFrames {
    pub dependency: Dep,
    pub generation: Generation,
    pub frames: Vec<FrameId>,
}

/// Plans `abstraction` over `snapshot`: the facts it computes, resting on the snapshot's stamps. No effects, no decline.
pub fn abstraction_plan<A: Abstraction>(abstraction: &A, snapshot: &Snapshot) -> Plan<Pending, A::Facts> {
    Plan { residual: abstraction.abstract_(snapshot), stamps: snapshot.stamps(), _state: PhantomData }
}

/// What a projection specializes: one row composition (a site's guard, a quickened form), a region, or a whole
/// program. Each names the `Projection` method that projects it, so `specialize` is one function for all three.
pub trait Subject<P: Projection> {
    fn project_on(&self, target: &mut P, snapshot: &Snapshot) -> Result<P::Residual, P::Refusal>;
}

impl<P: Projection> Subject<P> for Combinator {
    fn project_on(&self, target: &mut P, snapshot: &Snapshot) -> Result<P::Residual, P::Refusal> {
        target.project(self, snapshot)
    }
}

impl<P: Projection> Subject<P> for Region {
    fn project_on(&self, target: &mut P, snapshot: &Snapshot) -> Result<P::Residual, P::Refusal> {
        target.project_region(self, snapshot)
    }
}

impl<P: Projection<Program = Program>> Subject<P> for Program {
    fn project_on(&self, target: &mut P, snapshot: &Snapshot) -> Result<P::Residual, P::Refusal> {
        target.project_program(self, snapshot)
    }
}

/// Projects `subject` (a combinator, region or program) on `target` under `snapshot`'s facts, and records the
/// generations the snapshot's folds rest on.
pub fn specialize<S: Subject<P> + ?Sized, P: Projection>(
    subject: &S,
    snapshot: &Snapshot,
    target: &mut P,
) -> Result<Plan<Pending, P::Residual>, Decline<P::Refusal>> {
    if !snapshot.has_foldable() {
        return Err(Decline::NothingToSpecialize);
    }
    let residual = subject.project_on(target, snapshot).map_err(Decline::Refused)?;
    Ok(Plan { residual, stamps: snapshot.stamps(), _state: PhantomData })
}

/// Installs `plan` if every generation it rests on still holds; otherwise reports the ones that changed.
/// `admitted` is the cost model's proof that the plan pays for itself (`admission::admit`): an install that skipped
/// the model does not type.
pub fn install<R>(
    plan: Plan<Pending, R>,
    admitted: Admitted,
    registry: &mut impl Registry,
) -> Result<Entry<Live, R>, Stale> {
    let _ = admitted;
    publish_with(plan.residual, Cow::Owned(plan.stamps), registry)
}

/// Makes `residual` live, resting on `stamps`, if every generation they name still holds: the one frame of the
/// entry enrolls on all of them. For code a compiler published with the stamps it observed, which has no plan.
pub fn publish<R>(residual: R, stamps: &[Stamp], registry: &mut impl Registry) -> Result<Entry<Live, R>, Stale> {
    publish_with(residual, Cow::Borrowed(stamps), registry)
}

fn publish_with<R>(
    residual: R,
    stamps: Cow<'_, [Stamp]>,
    registry: &mut impl Registry,
) -> Result<Entry<Live, R>, Stale> {
    let changed: Vec<Changed> = stamps.iter().filter_map(|stamp| changed(stamp, &*registry)).collect();
    if !changed.is_empty() {
        return Err(Stale { changed });
    }
    let frame = Frame { id: registry.enroll(&stamps), state: PhantomData };
    Ok(Entry { frame, residual, evidence: Evidence::new(stamps) })
}

fn changed(stamp: &Stamp, registry: &impl Registry) -> Option<Changed> {
    let current = registry.generation(stamp.dependency);
    (current != stamp.generation).then_some(Changed {
        dependency: stamp.dependency,
        recorded: stamp.generation,
        current,
    })
}

/// Advances the changed dependency and reports the frames that rested on it.
pub fn invalidate(change: Change, registry: &mut impl Registry) -> AffectedFrames {
    let generation = registry.bump(change.dependency);
    let frames = registry.retire(change.dependency);
    AffectedFrames { dependency: change.dependency, generation, frames }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Combinator;
    use crate::abstraction::Proofs;
    use crate::projection::Facts;
    use crate::binding::{Dyn, Edge, Space};
    use crate::testing::{Relabel, leaf, observed, program};
    use crate::dependencies::Dependencies;

    const DEP: Dep = Dep::owner(Space(9), 7);

    #[test]
    fn a_plan_built_for_generation_one_goes_stale_after_a_bump() {
        Edge::scope(|edge| {
            let snapshot = observed(edge, DEP, Generation::INITIAL);
            let mut registry = Dependencies::new();
            let plan = specialize(&program(leaf(1)), &snapshot, &mut Relabel).expect("specializes");
            let affected = invalidate(Change { dependency: DEP }, &mut registry);
            assert_eq!(affected.generation, Generation(2));
            let stale = install(plan, crate::testing::admitted(), &mut registry).expect_err("the plan is stale");
            assert_eq!(
                stale.changed,
                vec![Changed { dependency: DEP, recorded: Generation(1), current: Generation(2) }]
            );
        });
    }

    #[test]
    fn an_installed_entry_is_affected_by_a_change_to_its_dependency() {
        Edge::scope(|edge| {
            let snapshot = observed(edge, DEP, Generation::INITIAL);
            let mut registry = Dependencies::new();
            let plan = specialize(&program(leaf(1)), &snapshot, &mut Relabel).expect("specializes");
            let entry = install(plan, crate::testing::admitted(), &mut registry).expect("generation one still holds");
            assert_eq!(entry.stamps(), &[Stamp { dependency: DEP, generation: Generation::INITIAL }]);
            let affected = invalidate(Change { dependency: DEP }, &mut registry);
            assert_eq!(affected.frames, vec![entry.frame()]);
        });
    }

    #[test]
    fn publication_keeps_single_evidence_inline_and_group_order_intact() {
        let mut registry = Dependencies::new();
        let first = Stamp { dependency: DEP, generation: Generation::INITIAL };
        let second = Stamp { dependency: Dep::shape(1), generation: Generation::INITIAL };
        let one = publish((), &[first], &mut registry).expect("one stamp");
        assert!(matches!(one.evidence, Evidence::One(stamp) if stamp == first));
        for stamps in [&[][..], &[first, second, first]] {
            let entry = publish((), stamps, &mut registry).expect("current stamps");
            assert_eq!(entry.stamps(), stamps);
        }
    }

    #[test]
    fn publish_enrolls_one_frame_for_its_stamps_and_refuses_stale_ones() {
        let mut registry = Dependencies::new();
        let current = Stamp { dependency: DEP, generation: Generation::INITIAL };
        let entry = publish(7u32, &[current], &mut registry).expect("the generation holds");
        assert_eq!(*entry.residual(), 7);
        assert_eq!(registry.mentions(DEP), 1, "one frame, however many stamps");
        assert_eq!(invalidate(Change { dependency: DEP }, &mut registry).frames, vec![entry.frame()]);
        let stale = publish(8u32, &[current], &mut registry).expect_err("the dependency moved on");
        assert_eq!(stale.changed[0].current, Generation(2));
        assert_eq!(registry.capacity(), 1, "a refused publication enrolls nothing");
    }

    #[test]
    fn specialize_declines_a_snapshot_with_nothing_to_fold() {
        let empty = Snapshot::new(Vec::new(), Vec::new(), vec![Dyn::new(1)], Vec::new());
        let declined = specialize(&program(Combinator::id()), &empty, &mut Relabel);
        assert_eq!(declined.err(), Some(Decline::NothingToSpecialize));
    }

    #[test]
    fn an_abstraction_plans_its_facts_on_the_snapshots_stamps() {
        Edge::scope(|edge| {
            let snapshot = observed(edge, DEP, Generation::INITIAL);
            let plan = abstraction_plan(&Proofs, &snapshot);
            assert!(Facts::holds(plan.residual(), 1));
            assert_eq!(plan.stamps(), snapshot.stamps().as_slice());
        });
    }
}
