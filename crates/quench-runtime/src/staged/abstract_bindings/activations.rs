//! How often a source body can allocate at a particular instruction.
//! Keep this separate from environment identity. A direct call from the
//! entry prefix proves at most one activation, without changing lexical scope.

use super::{Abstract, Location};
use crate::compile::aot_facts::Blocks;

/// The call edge a body is entered from: the caller, and the pc of the call in the caller.
pub(in crate::staged) type Edge = (u32, u32);

#[derive(Clone, Copy, Default)]
pub(super) enum Activation {
    #[default]
    Unseen,
    Entry,
    Direct(Edge),
    Repeated,
}

impl Activation {
    /// Re-solving one edge supplies the same evidence. A callback, a loop
    /// or a distinct incoming edge permanently widens it to repeated.
    fn observe(&mut self, edge: Option<Edge>) -> bool {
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
    activation: Activation,
    prefix: Option<usize>,
}

impl Abstract {
    pub(in crate::staged) fn enter_once(&mut self, entry: u32) {
        let bindings = self.bindings_mut();
        bindings.once.insert(entry as usize);
        bindings.bodies[entry as usize].activation = Activation::Entry;
    }

    pub(in crate::staged) fn observe_call(&mut self, source: u32, edge: Option<Edge>) {
        if !self.bindings_mut().bodies[source as usize]
            .activation
            .observe(edge)
        {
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
        if !body.activation.is_once_per_activation(open) {
            return;
        }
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

    /// The edge of the call at `(owner, pc)` when `owner` runs once and the call sits in its allocation prefix.
    pub(in crate::staged) fn entry_edge(&self, (owner, pc): (u32, u32)) -> Option<Edge> {
        let bindings = self.bindings();
        if !bindings.once.contains(owner as usize) {
            return None;
        }
        ((pc as usize) < bindings.bodies[owner as usize].prefix?).then_some((owner, pc))
    }

    /// Whether the instruction at `pc` runs at most once per activation of `owner`: it lies before the first backward
    /// target of a body the solve enters once or from one edge. Read after the solve, so it watches nothing.
    pub(in crate::staged) fn at_most_once(&self, owner: u32, pc: u32) -> bool {
        let Some(body) = self.bindings().bodies.get(owner as usize) else {
            return false;
        };
        body.activation.is_once_per_activation(!self.closed())
            && body.prefix.is_some_and(|end| (pc as usize) < end)
    }

    pub(in crate::staged) fn allocated_once(&mut self, owner: u32, pc: u32) -> bool {
        let body = &self.bindings().bodies[owner as usize];
        if !body.prefix.is_some_and(|end| (pc as usize) < end) {
            return false;
        }
        if matches!(body.activation, Activation::Direct(_)) {
            self.watch(Location::Activation(owner));
        }
        self.runs_once_activation(owner)
    }

    /// Whether the activations of body `index` run at most once in total: it is a run-once entry, or it is only
    /// called from the allocation prefix of a run-once entry, which still runs once.
    fn runs_once_activation(&self, index: u32) -> bool {
        let bindings = self.bindings();
        match bindings.bodies[index as usize].activation {
            Activation::Entry => true,
            Activation::Direct((caller, _)) => bindings.once.contains(caller as usize),
            Activation::Unseen | Activation::Repeated => false,
        }
    }

    /// Whether the allocation at `pc` of `owner` runs at most once in each activation of `owner`,
    /// whatever their count: it precedes every backward target (`allocation_prefix`).
    pub(in crate::staged) fn allocated_per_activation(&self, owner: u32, pc: u32) -> bool {
        self.bindings().bodies[owner as usize]
            .prefix
            .is_some_and(|end| (pc as usize) < end)
    }

    /// Whether body `index` runs at most once in a run of the program and holds no backward target, so no
    /// instruction of it repeats: the entry, or a body only called from the entry's allocation prefix, while the
    /// entry is still run once. Read after the solve.
    pub fn runs_once(&self, index: u32) -> bool {
        self.bindings().bodies[index as usize].prefix == Some(usize::MAX)
            && self.runs_once_activation(index)
    }
}
