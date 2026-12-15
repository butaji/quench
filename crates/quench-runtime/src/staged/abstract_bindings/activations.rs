//! How often a source body can allocate at a particular instruction.
//! Keep this separate from environment identity. A direct call from the
//! entry prefix proves at most one activation, without changing lexical scope.

use super::{Abstract, Location};
use crate::compile::aot_facts::Blocks;

/// Evidence that a call instruction in this summary executes at most once.
/// A lexical address alone cannot authorize a direct activation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::staged) struct DirectEdge {
    summary: u32,
    pc: u32,
}

#[derive(Clone, Copy, Default)]
pub(super) enum Activation {
    #[default]
    Unseen,
    Entry,
    Direct(DirectEdge),
    Repeated,
}

impl Activation {
    /// Re-solving one edge supplies the same evidence. A callback, a loop
    /// or a distinct incoming edge permanently widens it to repeated.
    fn observe(&mut self, edge: Option<DirectEdge>) -> bool {
        match (*self, edge) {
            (Self::Unseen, Some(from)) => *self = Self::Direct(from),
            (Self::Direct(old), Some(from)) if old == from => {}
            (Self::Repeated, _) => {}
            (old, _) => {
                *self = Self::Repeated;
                return !matches!(old, Self::Unseen);
            }
        }
        false
    }

    pub(super) const fn is_once_per_activation(self, open: bool) -> bool {
        open || matches!(self, Self::Entry | Self::Direct(_))
    }
}

#[derive(Default)]
pub(super) struct Body {
    /// Lexical bindings see every version. A table belongs only to
    /// the summary that allocates it, including the first version.
    activation: Activation,
    summary: Activation,
    prefix: Option<usize>,
}

impl Abstract {
    pub(in crate::staged) fn enter_once(&mut self, entry: u32) {
        let bindings = self.bindings_mut();
        bindings.once.insert(entry as usize);
        let body = &mut bindings.bodies[entry as usize];
        body.activation = Activation::Entry;
        body.summary = Activation::Entry;
    }

    /// A distinct version contributes an edge to the lexical environment
    /// without contributing an edge to the default summary.
    pub(in crate::staged) fn observe_summary(&mut self, source: u32, body: u32, edge: Option<DirectEdge>) {
        if body != source {
            self.observe_activation(source, edge, false);
            let bodies = &mut self.bindings_mut().bodies;
            if bodies.len() <= body as usize {
                bodies.resize_with(body as usize + 1, Body::default);
            }
        }
        self.observe_call(body, edge);
    }

    pub(in crate::staged) fn observe_call(&mut self, source: u32, edge: Option<DirectEdge>) {
        self.observe_activation(source, edge, true);
    }

    fn observe_activation(&mut self, source: u32, edge: Option<DirectEdge>, enters: bool) {
        let body = &mut self.bindings_mut().bodies[source as usize];
        let retired = enters && body.summary.observe(edge);
        if !body.activation.observe(edge) && !retired {
            return;
        }
        if self.bindings().once.contains(source as usize) {
            self.bindings_mut().once.remove(source as usize);
            self.mark_grown();
        } else {
            self.changed(Location::Activation(source));
        }
    }

    /// No instruction before the first backward target can execute twice
    /// within an activation, however many activations the body has. Include
    /// handler and table edges in the proof.
    pub(in crate::staged) fn allocation_prefix(&mut self, index: u32, blocks: &Blocks) {
        // An open solve enters its body once per activation, whatever calls it: the prefix alone bounds its allocations.
        let open = !self.closed();
        let bindings = self.bindings_mut();
        if open && bindings.bodies.len() <= index as usize {
            bindings.bodies.resize_with(index as usize + 1, Body::default);
        }
        let Some(body) = bindings.bodies.get_mut(index as usize) else {
            return;
        };
        // The prefix belongs to the control-flow graph. A repeated call
        // still enters a fresh activation with the same local prefix.
        body.prefix.get_or_insert_with(|| {
            blocks
                .targets
                .iter()
                .enumerate()
                .flat_map(|(from, targets)| targets.iter().filter(move |&&to| to <= from))
                .map(|&to| blocks.ranges[to].start)
                .min()
                .unwrap_or(usize::MAX)
        });
    }

    pub(in crate::staged) fn entry_edge(&self, (owner, pc): (u32, u32)) -> Option<(u32, u32)> {
        let bindings = self.bindings();
        if !bindings.once.contains(owner as usize) {
            return None;
        }
        self.allocation_activation(owner, pc).map(|_| (owner, pc))
    }

    /// Closed row replay can see an allocation from the outer solve without
    /// owning its binding table. Only a local prefix proves an activation.
    fn allocation_activation(&self, owner: u32, pc: u32) -> Option<Activation> {
        let body = self.bindings().bodies.get(owner as usize)?;
        ((pc as usize) < body.prefix?).then_some(body.activation)
    }

    /// Whether the instruction at `pc` runs at most once per activation of `owner`: it lies before the first backward
    /// target of a body the solve enters once or from one edge. Read after the solve, so it watches nothing.
    pub(in crate::staged) fn at_most_once(&self, owner: u32, pc: u32) -> bool {
        self.allocation_activation(owner, pc)
            .is_some_and(|activation| activation.is_once_per_activation(!self.closed()))
    }

    pub(in crate::staged) fn allocated_once(&mut self, owner: u32, pc: u32) -> bool {
        let activation = self.allocation_activation(owner, pc);
        activation.is_some_and(|a| self.unique(owner, a))
    }

    /// Subscribe before issuing the proof. A second incoming edge must
    /// invalidate downstream users even if the lexical address is unchanged.
    pub(in crate::staged) fn direct_edge(&mut self, summary: u32, pc: u32) -> Option<DirectEdge> {
        let body = self.bindings().bodies.get(summary as usize)?;
        if pc as usize >= body.prefix? {
            return None;
        }
        self.unique(summary, body.summary).then_some(DirectEdge { summary, pc })
    }

    fn unique(&mut self, owner: u32, activation: Activation) -> bool {
        match activation {
            Activation::Entry => {}
            Activation::Direct(_) => self.watch(Location::Activation(owner)),
            Activation::Unseen | Activation::Repeated => return false,
        }
        true
    }

    /// Whether the allocation at `pc` of `owner` runs at most once in each activation of `owner`,
    /// whatever their count: it precedes every backward target (`allocation_prefix`).
    pub(in crate::staged) fn allocated_per_activation(&self, owner: u32, pc: u32) -> bool {
        self.allocation_activation(owner, pc).is_some()
    }

    /// Whether body `index` runs at most once in a run of the program and holds no backward target, so no
    /// instruction of it repeats: the entry, or a body only called from the entry's allocation prefix, while the
    /// entry is still run once. Read after the solve.
    pub fn runs_once(&self, index: u32) -> bool {
        matches!(
            self.bindings().bodies.get(index as usize),
            Some(Body { prefix: Some(usize::MAX), activation: Activation::Entry | Activation::Direct(_), .. })
        )
    }
}

#[test]
fn replay_without_a_binding_table_cannot_prove_an_outer_allocation_unique() {
    let mut replay = Abstract::default();
    assert!(!replay.allocated_once(3, 0));
    assert!(!replay.allocated_per_activation(3, 0));
    assert!(!replay.at_most_once(3, 0));
    assert!(!replay.runs_once(3));
    assert_eq!(replay.entry_edge((3, 0)), None);
}

#[test]
fn a_second_call_edge_retires_uniqueness_but_preserves_the_local_prefix() {
    let mut stage = Abstract::default();
    stage.bindings_mut().bodies.push(Body {
        activation: Activation::Unseen,
        summary: Activation::Unseen,
        prefix: Some(4),
    });
    stage.bindings_mut().bodies.push(Body {
        activation: Activation::Entry,
        summary: Activation::Entry,
        prefix: Some(4),
    });
    let first = stage.direct_edge(1, 2);
    stage.observe_call(0, first);
    assert!(stage.allocated_once(0, 3));
    assert!(!stage.allocated_once(0, 4));
    stage.observe_call(0, first);
    assert!(stage.allocated_once(0, 3));
    let second = stage.direct_edge(1, 3);
    stage.observe_call(0, second);
    assert!(!stage.allocated_once(0, 3));
    assert!(stage.allocated_per_activation(0, 3));
    assert!(!stage.allocated_per_activation(0, 4));
}

#[test]
fn equal_call_offsets_in_distinct_summaries_do_not_share_a_direct_edge() {
    let mut stage = Abstract::default();
    let bodies = &mut stage.bindings_mut().bodies;
    bodies.resize_with(5, || Body {
        activation: Activation::Unseen,
        summary: Activation::Unseen,
        prefix: Some(4),
    });
    bodies[0].activation = Activation::Entry;
    bodies[0].summary = Activation::Entry;
    let left = stage.direct_edge(0, 0);
    let right = stage.direct_edge(0, 1);
    stage.observe_summary(1, 1, left);
    stage.observe_summary(1, 4, right);
    assert!(!stage.allocated_once(1, 0));

    let first = stage.direct_edge(1, 2);
    let second = stage.direct_edge(4, 2);
    stage.observe_call(2, first);
    assert!(stage.allocated_once(2, 0));
    stage.observe_call(2, second);
    assert!(!stage.allocated_once(2, 0));
}
