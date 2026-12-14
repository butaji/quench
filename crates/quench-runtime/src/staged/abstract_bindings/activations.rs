//! How often a source body can allocate at a particular instruction.
//! Keep this separate from environment identity. A direct call from the
//! entry prefix proves at most one activation, without changing lexical scope.

use super::{Abstract, Binding, Location, Slot};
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

    /// The binding environment `slot` of the entry body `entry` names.
    pub(in crate::staged) fn entry_binding(&self, entry: u32, slot: u16) -> Binding {
        self.bindings().scopes.slot(entry, slot)
    }

    /// Whether `entry` is still the one activation the solve proves: no call has entered it again.
    pub(in crate::staged) fn entered_once(&self, entry: u32) -> bool {
        self.bindings().once == Some(entry)
    }

    /// The value of module cell `slot` of the entry body `entry` as the solve leaves it: every store to it, and its
    /// start where `stored` does not hold on every normal exit of the body.
    pub(in crate::staged) fn exported_value(&mut self, entry: u32, slot: u16, stored: bool) -> Slot {
        let binding = self.entry_binding(entry, slot);
        self.binding(binding, stored)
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
    /// within an activation, however many activations the body has. Include
    /// handler and table edges in the proof.
    pub(in crate::staged) fn allocation_prefix(&mut self, index: u32, blocks: &Blocks) {
        let Some(body) = self.bindings_mut().bodies.get_mut(index as usize) else {
            return;
        };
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

    pub(in crate::staged) fn entry_edge(&self, (owner, pc): (u32, u32)) -> Option<u32> {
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
            _ => false,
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
        let bindings = self.bindings();
        let body = &bindings.bodies[index as usize];
        bindings.once.is_some()
            && matches!(body.activation, Activation::Entry | Activation::Direct(_))
            && body.prefix == Some(usize::MAX)
    }
}
