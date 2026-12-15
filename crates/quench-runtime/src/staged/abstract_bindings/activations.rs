//! How often a source body can allocate at a particular instruction.
//! Each prefix call inherits the activation bound of the exact summary
//! that called it. A version and its source share lexical scope but can
//! have different activation bounds.

use super::{Abstract, AbstractFrame, Binding, Effect, Initial, Location, Slot};
use crate::compile::aot_facts::Blocks;

/// A dense home in a residual environment. Equal lexical offsets in
/// distinct scopes must never address the same residual cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EnvironmentId(u16);

impl From<EnvironmentId> for usize {
    fn from(id: EnvironmentId) -> Self {
        Self::from(id.0)
    }
}

impl AbstractFrame {
    /// A nil declaration leaves the implicit initial value in place. Do
    /// not put it into the set of later writes or prove initialization
    /// from it. A subsequent explicit reset must still join the store.
    pub(super) fn initial_nil(&self, stage: &Abstract, binding: Binding, value: Slot) -> bool {
        let Binding::Slot { owner, slot } = binding else {
            return false;
        };
        let scopes = &stage.bindings().scopes;
        let fact = if stage.single(binding) {
            super::Stored::Binding(binding)
        } else {
            super::Stored::Local(slot)
        };
        stage.bare.is_some()
            && value.ty == crate::typed_ir::Type::UNDEFINED
            && stage.once_per_frame(owner, self.at.1)
            && scopes.declaration(self.at)
            && matches!(scopes.initial(binding), Initial::Undefined)
            && !self.stored.contains(&fact)
    }

    pub(super) fn environment_access(
        &mut self,
        stage: &mut Abstract,
        binding: Binding,
        value: Slot,
        write: bool,
    ) {
        if let Some(slot) = stage.environment_id(binding) {
            self.effect = Some(Effect::Environment { slot, value, write });
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) enum Activation {
    #[default]
    Unseen,
    Entry,
    Direct((u32, u32)),
    Repeated,
}

impl Activation {
    /// Re-solving one edge supplies the same evidence. A callback, a loop
    /// or a distinct incoming edge permanently widens it to repeated.
    fn observe(&mut self, edge: Option<(u32, u32)>) -> bool {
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

    pub(in crate::staged) fn observe_call(&mut self, source: u32, edge: Option<(u32, u32)>) {
        let bodies = &mut self.bindings_mut().bodies;
        if bodies.len() <= source as usize {
            bodies.resize_with(source as usize + 1, Body::default);
        }
        if !bodies[source as usize].activation.observe(edge) {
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
            bindings
                .bodies
                .resize_with(index as usize + 1, Body::default);
        }
        let Some(body) = bindings.bodies.get_mut(index as usize) else {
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

    /// A reachable cycle necessarily has both a back edge and an
    /// entrance. That join is Repeated, so every chain terminates.
    fn unique(mut owner: u32, mut lookup: impl FnMut(u32) -> Activation) -> bool {
        loop {
            match lookup(owner) {
                Activation::Entry => return true,
                Activation::Direct((parent, _)) => owner = parent,
                Activation::Unseen | Activation::Repeated => return false,
            }
        }
    }

    pub(in crate::staged) fn allocated_once(&mut self, owner: u32, pc: u32) -> bool {
        self.once_per_frame(owner, pc) && self.single_entry(owner)
    }

    pub(in crate::staged) fn single_entry(&mut self, summary: u32) -> bool {
        self.bindings().once.is_some() && Self::unique(summary, |index| {
            self.watch(Location::Activation(index));
            self.bindings().bodies[index as usize].activation
        })
    }

    /// The bare program can also provision a nested scope whose entire
    /// call chain is single-entry. Parameters still belong to the call
    /// frame and dead zones keep their own initialization protocol.
    fn environment_id(&mut self, binding: Binding) -> Option<EnvironmentId> {
        let Binding::Slot { owner, .. } = binding else {
            return None;
        };
        if !self.single(binding)
            && !(self.bare.is_some()
                && matches!(self.bindings().scopes.initial(binding), Initial::Undefined)
                && self.allocated_once(owner, 0))
        {
            return None;
        }
        let addresses = &mut self.bindings_mut().addresses;
        if let Some(&id) = addresses.get(&binding) {
            return Some(id);
        }
        let id = EnvironmentId(u16::try_from(addresses.len()).ok()?);
        addresses.insert(binding, id);
        Some(id)
    }

    /// Every invocation has a fresh frame, even when one call edge
    /// executes repeatedly. A prefix allocation needs only one slot there.
    pub(in crate::staged) fn once_per_frame(&self, owner: u32, pc: u32) -> bool {
        self.bindings()
            .bodies
            .get(owner as usize)
            .and_then(|body| body.prefix)
            .is_some_and(|end| (pc as usize) < end)
    }

    /// Whole-program contents require a single activation on a closed solve.
    pub(in crate::staged) fn at_most_once(&self, owner: u32, pc: u32) -> bool {
        self.once_per_frame(owner, pc)
            && (!self.closed()
                || Self::unique(owner, |index| {
                    self.bindings().bodies[index as usize].activation
                }))
    }
}
