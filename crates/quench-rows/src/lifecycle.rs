//! The specialization lifecycle, as types:
//!
//! - `specialize(program, snapshot, target)` projects the program on the target tier and mints a `Plan<Pending, _>`;
//! - `install(plan, admitted, registry)` checks every generation the plan rests on and mints an `Entry<Live, _>`, or `Stale`;
//! - `invalidate(change, registry)` bumps a dependency and reports the frames that rested on it.
//!
//! Plans and entries have private fields and no public constructor, so these functions are the only way to make
//! either. The projection side never sees the registry: `install` and `invalidate` take it as an argument.

use core::marker::PhantomData;

use crate::admission::Admitted;
use crate::binding::{Dep, Generation, Stamp};
use crate::projection::Projection;
use crate::region::Program;
use crate::registry::{FrameId, Registry};
use crate::snapshot::Snapshot;

/// The state of a plan not yet installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pending;

/// The state of an entry the registry holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Live;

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
/// use quench_rows::registry::FrameId;
/// let _ = Entry::<Live, u32> { frame: FrameId(0), residual: 1, stamps: Vec::new(), _state: std::marker::PhantomData };
/// ```
#[derive(Debug)]
pub struct Entry<S, R> {
    frame: FrameId,
    residual: R,
    stamps: Vec<Stamp>,
    _state: PhantomData<S>,
}

impl<R> Entry<Live, R> {
    pub fn frame(&self) -> FrameId {
        self.frame
    }
    pub fn residual(&self) -> &R {
        &self.residual
    }
    pub fn stamps(&self) -> &[Stamp] {
        &self.stamps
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

/// Projects `program` on `target` under `snapshot`'s facts, and records the generations the snapshot's folds rest on.
pub fn specialize<P: Projection>(
    program: &Program,
    snapshot: &Snapshot,
    target: &mut P,
) -> Result<Plan<Pending, P::Residual>, Decline<P::Refusal>> {
    if !snapshot.has_foldable() {
        return Err(Decline::NothingToSpecialize);
    }
    let residual = target.project_program(program, snapshot).map_err(Decline::Refused)?;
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
    let changed: Vec<Changed> = plan.stamps.iter().filter_map(|stamp| changed(stamp, &*registry)).collect();
    if !changed.is_empty() {
        return Err(Stale { changed });
    }
    let frame = registry.enroll(&plan.stamps);
    Ok(Entry { frame, residual: plan.residual, stamps: plan.stamps, _state: PhantomData })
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
    use std::collections::BTreeMap;

    use super::*;
    use crate::Combinator;
    use crate::binding::{Dependency, Dyn, Edge, Fact, Stable};
    use crate::snapshot::Proof;
    use crate::testing::{Relabel, leaf, program};

    const DEP: Dep = Dep::new(7);

    /// A fake registry: every dependency starts at `Generation::INITIAL`, frames are the stamps they were enrolled with.
    #[derive(Default)]
    struct Fake {
        generations: BTreeMap<u32, Generation>,
        frames: Vec<Vec<Stamp>>,
    }

    impl Registry for Fake {
        fn generation(&self, dependency: Dep) -> Generation {
            self.generations.get(&dependency.id()).copied().unwrap_or(Generation::INITIAL)
        }
        fn bump(&mut self, dependency: Dep) -> Generation {
            let next = Generation(self.generation(dependency).0 + 1);
            self.generations.insert(dependency.id(), next);
            next
        }
        fn enroll(&mut self, stamps: &[Stamp]) -> FrameId {
            self.frames.push(stamps.to_vec());
            FrameId(self.frames.len() as u32 - 1)
        }
        fn retire(&mut self, dependency: Dep) -> Vec<FrameId> {
            let retired: Vec<FrameId> = (0..)
                .zip(&self.frames)
                .filter(|(_, stamps)| stamps.iter().any(|stamp| stamp.dependency == dependency))
                .map(|(id, _)| FrameId(id))
                .collect();
            for frame in &retired {
                self.frames[frame.0 as usize].clear();
            }
            retired
        }
    }

    #[derive(Clone, Copy)]
    struct Even;
    impl Fact for Even {
        type Subject = u64;
        fn holds(self, subject: &u64) -> bool {
            subject.is_multiple_of(2)
        }
    }

    /// A snapshot with one stable value and one proof, both resting on `DEP` at the initial generation.
    fn observed(edge: &Edge<'_>) -> Snapshot {
        let proven = edge.check(Even, &4).expect("4 is even");
        let stable = Stable::promote(Dyn::new(4), proven, DEP, Generation::INITIAL);
        let stamp = Stamp { dependency: DEP, generation: Generation::INITIAL };
        Snapshot::new(Vec::new(), vec![stable], Vec::new(), vec![Proof::new(1, proven, stamp)])
    }

    #[test]
    fn a_plan_built_for_generation_one_goes_stale_after_a_bump() {
        Edge::scope(|edge| {
            let snapshot = observed(edge);
            let mut registry = Fake::default();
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
            let snapshot = observed(edge);
            let mut registry = Fake::default();
            let plan = specialize(&program(leaf(1)), &snapshot, &mut Relabel).expect("specializes");
            let entry = install(plan, crate::testing::admitted(), &mut registry).expect("generation one still holds");
            assert_eq!(entry.stamps(), &[Stamp { dependency: DEP, generation: Generation::INITIAL }]);
            let affected = invalidate(Change { dependency: DEP }, &mut registry);
            assert_eq!(affected.frames, vec![entry.frame()]);
        });
    }

    #[test]
    fn specialize_declines_a_snapshot_with_nothing_to_fold() {
        let empty = Snapshot::new(Vec::new(), Vec::new(), vec![Dyn::new(1)], Vec::new());
        let declined = specialize(&program(Combinator::id()), &empty, &mut Relabel);
        assert_eq!(declined.err(), Some(Decline::NothingToSpecialize));
    }
}
