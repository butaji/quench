//! How often a source body can allocate at a particular instruction.
//! Keep this separate from environment identity. A direct call from the
//! entry prefix proves at most one activation, without changing lexical scope.

use crate::bytecode::Atom;
use super::{Abstract, Location};
use crate::compile::aot_facts::Blocks;

#[derive(Clone, Copy, Default)]
pub(super) enum Activation {
    #[default]
    Unseen,
    Entry,
    Direct(u32),
    Repeated,
}

impl Activation {
    /// Re-solving one edge supplies the same evidence. A callback, a loop
    /// or a distinct incoming edge permanently widens it to repeated.
    fn observe(&mut self, edge: Option<u32>) -> bool {
        match (*self, edge) {
            (Self::Unseen, Some(pc)) => *self = Self::Direct(pc),
            (Self::Direct(old), Some(pc)) if old == pc => {}
            (Self::Repeated, _) => {}
            (old, _) => {
                *self = Self::Repeated;
                return !matches!(old, Self::Unseen);
            }
        }
        false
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
        bindings.once = Some(entry);
        bindings.bodies[entry as usize].activation = Activation::Entry;
    }

    pub(in crate::staged) fn observe_call(&mut self, source: u32, edge: Option<u32>) {
        if !self.bindings_mut().bodies[source as usize]
            .activation
            .observe(edge)
        {
            return;
        }
        if self.bindings().once == Some(source) {
            self.bindings_mut().once = None;
            self.mark_grown();
        } else {
            self.changed(Location::Activation(source));
        }
    }

    /// No instruction before the first backward target can execute twice
    /// within an activation. Include handler and table edges in the proof.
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
        if !(open || matches!(body.activation, Activation::Entry | Activation::Direct(_))) {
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

    pub(in crate::staged) fn entry_edge(&self, (owner, pc): (u32, u32)) -> Option<Atom> {
        let bindings = self.bindings();
        if bindings.once != Some(owner) {
            return None;
        }
        ((pc as usize) < bindings.bodies[owner as usize].prefix?).then_some(pc)
    }

    pub(in crate::staged) fn allocated_once(&mut self, owner: u32, pc: u32) -> bool {
        let bindings = self.bindings();
        if bindings.once.is_none() {
            return false;
        }
        let body = &bindings.bodies[owner as usize];
        if !body.prefix.is_some_and(|end| (pc as usize) < end) {
            return false;
        }
        match body.activation {
            Activation::Entry => true,
            Activation::Direct(_) => {
                self.watch(Location::Activation(owner));
                true
            }
            Activation::Unseen | Activation::Repeated => false,
        }
    }

    /// Whether the instruction at `pc` runs at most once per activation of `owner`: it lies before the first backward
    /// target of a body the solve enters once or from one edge. Read after the solve, so it watches nothing.
    pub(in crate::staged) fn at_most_once(&self, owner: u32, pc: u32) -> bool {
        let Some(body) = self.bindings().bodies.get(owner as usize) else {
            return false;
        };
        let once_per_activation = !self.closed() || matches!(body.activation, Activation::Entry | Activation::Direct(_));
        once_per_activation && body.prefix.is_some_and(|end| (pc as usize) < end)
    }
}
