//! Vm environment: capture chain.

use crate::heap::EnvironmentRead;
use super::*;

/// The parent and dense slots of a function environment other than a root, the storage a capture
/// walk reads as it is; `None` for any other environment.
fn function_storage(
    cell: Option<&crate::heap::EnvironmentRecord>,
) -> Option<(Value, crate::heap::EnvironmentRun)> {
    match cell {
        Some(crate::heap::EnvironmentRecord {
            parent,
            function,
            slots,
            ..
        }) if *function != u32::MAX && *function != super::super::ROOT_FUNCTION_ID => {
            Some((*parent, *slots))
        }
        _ => None,
    }
}

impl Vm {
    /// The environment `depth` function layers out from an activation's captures
    /// (`owner_capture_env`), from its environment `env`, which is its own when `captured`.
    pub fn environment_capture_env(&self, env: Value, captured: bool, depth: u16) -> Option<Value> {
        let mut env = if captured {
            let crate::heap::EnvironmentRecord { parent, .. } =
                self.heap.reachable_environment(env)?;
            *parent
        } else {
            env
        };
        env = self.skip_with_environment_layers(env)?;
        for _ in 0..depth {
            let crate::heap::EnvironmentRecord { parent, .. } =
                self.heap.reachable_environment(env)?;
            env = self.skip_with_environment_layers(*parent)?;
        }
        Some(env)
    }

    #[inline(never)]
    pub(super) fn skip_function_less_layers(&self, mut env: Value) -> Option<Value> {
        while let Some(crate::heap::EnvironmentRecord {
            parent,
            function,
            slots,
            scope,
        }) = self.heap.environment(env)
        {
            let view = self.heap.scope_view(*scope);
            if *function != u32::MAX {
                debug_assert!(view.with_objects().is_empty());
                break;
            }
            // Only a slotless, non-eval layer can be a lexical-this wrapper, so its dynamic
            // bindings are read only after those field checks pass.
            let lexical_this_wrapper = !view.root_eval_scope()
                && self.heap.environment_runs.is_empty(*slots)
                && {
                let dynamic_bindings = self.heap.environment_bindings(env)?;
                dynamic_bindings.is_empty()
                    || (dynamic_bindings.len() == 1
                        && dynamic_bindings[0].0 == self.atom.runtime.lexical_this)
            };
            if view.with_objects().is_empty() && !lexical_this_wrapper {
                break;
            }
            env = *parent;
        }
        Some(env)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn capture(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        depth: u16,
        slot: u16,
    ) -> Result<Value, JsError> {
        match self.direct_capture(owner, depth, slot) {
            Some(value) => Ok(value),
            None => self.walked_capture(p, owner, depth, slot),
        }
    }

    /// The capture read when every layer on the walk belongs to a function, so no with-object
    /// or lexical-this wrapper is skipped, and the binding is an initialized slot its
    /// environment owns: a non-root slot, or a root slot no projection reads through. One cell
    /// read per layer; anything else is `None`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn direct_capture(
        &self,
        owner: VarOwner,
        depth: u16,
        slot: u16,
    ) -> Option<Value> {
        let view = self.owner_view(owner);
        let (slots, root) =
            self.environment_capture_slots(view.environment(), view.owns_environment(), depth)?;
        self.owned_capture(slots, root, slot)
    }

    /// `slot` of a capture walk's environment when the environment owns the binding: any slot
    /// of a non-root function's environment; of a root environment (`root` names its program),
    /// only a slot no projection reads through.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn owned_capture(
        &self,
        slots: crate::heap::EnvironmentRun,
        root: Option<Option<u32>>,
        slot: u16,
    ) -> Option<Value> {
        if let Some(program) = root
            && !self.root_environment_slot_is_binding(program, slot)
        {
            return None;
        }
        self.slot_binding(slots, slot)
    }

    /// `owned_capture`, also answering a root slot's projection where reading it runs no guest
    /// code and throws nothing (`plain_projected_root_binding`): one decision per read, from
    /// the slot's rule (`ProgramStore::root_slot`); with the global var whose global object
    /// property answered it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn plain_capture(
        &self,
        slots: crate::heap::EnvironmentRun,
        root: Option<Option<u32>>,
        slot: u16,
    ) -> Option<Value> {
        use crate::bytecode::RootSlotRule;
        let Some(program) = root else {
            return self.slot_binding(slots, slot);
        };
        let owner = program.map_or(self.active.program, super::super::ProgramId::from_raw);
        match self.programs.root_slot(owner, slot) {
            RootSlotRule::Binding => self.slot_binding(slots, slot),
            RootSlotRule::GlobalLexical(atom) => {
                match self.realm.binding(atom) {
                    Some(value) => (!value.is_deleted()).then_some(value),
                    None => self.slot_binding(slots, slot),
                }
            }
            RootSlotRule::GlobalVar(atom) if self.eval.direct_var_program != Some(owner) => {
                self.plain_named_get(self.realm.globals, atom)
            }
            RootSlotRule::GlobalVar(_) | RootSlotRule::Import => None,
        }
    }

    /// The program of a root environment whose slots are not all the bindings, or `None` for any other environment.
    fn capture_root_program(
        &self,
        function: u32,
        scope: crate::heap::ScopeView<'_>,
    ) -> Option<Option<u32>> {
        (function == super::super::ROOT_FUNCTION_ID)
            .then(|| scope.program())
            .filter(|program| {
                !self.programs.root_slots_are_bindings(
                    program.map_or(self.active.program, super::super::ProgramId::from_raw),
                )
            })
    }

    /// The slots a direct capture at `depth` reads, and a root environment's program (`owned_capture`):
    /// the walk from an activation's environment `env` (past its own once `captured`), function layers only.
    pub fn environment_capture_slots(
        &self,
        env: Value,
        captured: bool,
        depth: u16,
    ) -> Option<(crate::heap::EnvironmentRun, Option<Option<u32>>)> {
        let mut cell = self.heap.environment(env)?;
        if captured {
            let crate::heap::EnvironmentRecord { parent, .. } = cell;
            cell = self.heap.environment(*parent)?;
        }
        let mut remaining = depth;
        loop {
            let crate::heap::EnvironmentRecord {
                parent,
                function,
                slots,
                scope,
                ..
            } = cell;
            if *function == u32::MAX {
                return None;
            }
            if remaining == 0 {
                // A root whose every slot is the binding (an import-free module's, a strict
                // eval's) is read as any function environment: its dense slots, no projection.
                let root = self.capture_root_program(*function, self.heap.scope_view(*scope));
                return Some((*slots, root));
            }
            remaining -= 1;
            cell = self.heap.environment(*parent)?;
        }
    }

    /// Links each function environment's dense storage on the walk from `env` to `depth` to
    /// its parent's (`EnvironmentRuns::link`), for an activation's later outer captures
    /// (`Reads::of_captures`): only where both are function environments other than a
    /// root, whose dense slots a capture walk reads as they are.
    #[inline(never)]
    pub fn link_capture_chain(&self, env: Value, depth: u16) {
        let epoch = self.heap.collection_epoch();
        let runs = &self.heap.environment_runs;
        let Some((mut parent, mut storage)) = function_storage(self.heap.environment(env)) else {
            return;
        };
        for _ in 0..depth {
            let Some((next_parent, parent_storage)) =
                function_storage(self.heap.environment(parent))
            else {
                return;
            };
            if let Some(parent_record) = parent.direct_environment_index() {
                // SAFETY: both runs belong to live heap environments in this collection.
                unsafe {
                    crate::heap::EnvironmentRuns::link(
                        runs.base(),
                        storage,
                        parent_record,
                        parent_storage,
                        epoch,
                    )
                };
            }
            (parent, storage) = (next_parent, parent_storage);
        }
    }

    /// `slot` at the end of a capture walk `walked_capture_slots` remembers, when that end is
    /// a function environment holding the slot densely; `None` leaves the read to the walk.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn remembered_capture(
        &self,
        env: Value,
        captured: bool,
        depth: u16,
        slot: u16,
    ) -> Option<Value> {
        let walk = &self.call.capture_walks[capture_walk_index(env, depth)?];
        let run = walk.cache.slots?;
        if walk.depth != depth
            || walk.cache.env != env
            || walk.cache.captured != captured
            || walk.cache.root.is_some()
        {
            return None;
        }
        // As `walked_capture_slots`: the walk ends at a live cell; a collection clears it.
        let runs = &self.heap.environment_runs;
        runs.is_dense(run).then_some(())?;
        runs.dense_plain(run, usize::from(slot))
    }

    /// `environment_capture_slots` through the walks it remembers (`capture_walks`): a walk
    /// from the same environment, equally its own or not, to the same depth in the same
    /// collection ends at the same live cell, whose slot storage never moves. A collection clears
    /// every walk (`Vm::forget_capture_walks`), so a hit compares no epoch.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn walked_capture_slots(
        &mut self,
        env: Value,
        captured: bool,
        depth: u16,
    ) -> Option<(crate::heap::EnvironmentRun, Option<Option<u32>>)> {
        let index = capture_walk_index(env, depth)?;
        let walk = &self.call.capture_walks[index];
        if walk.depth == depth
            && walk.cache.env == env
            && walk.cache.captured == captured
            && let Some(run) = walk.cache.slots
        {
            return Some((run, walk.cache.root));
        }
        self.refill_capture_walk(index, env, captured, depth)
    }

    /// Resolves the capture slots of `env` at `depth` on a walk-cache miss, and stores them in walk
    /// `index` until the next collection.
    fn refill_capture_walk(
        &mut self,
        index: usize,
        env: Value,
        captured: bool,
        depth: u16,
    ) -> Option<(crate::heap::EnvironmentRun, Option<Option<u32>>)> {
        let (slots, root) = self.environment_capture_slots(env, captured, depth)?;
        self.call.capture_walks[index] = CaptureWalk {
            depth,
            cache: CaptureCache {
                env,
                captured,
                slots: Some(slots),
                root,
            },
        };
        Some((slots, root))
    }

    /// Clears every remembered capture walk and every frame's innermost capture slots, on the
    /// stack and in the frame pool: a collection may free or move the cells they name. Suspended
    /// frames are kept as records (`FrameRecord`), which hold none.
    #[cold]
    pub(in crate::vm) fn forget_capture_walks(&mut self) {
        self.call.capture_walks.clear();
        for frame in self.frames.iter_mut().chain(self.reuse.frames.iter_mut()) {
            frame.capture_cache = CaptureCache::EMPTY;
        }
    }

    /// The frame's cached innermost slots and root program while the cache is current
    /// (`cached_direct_capture`). A collection clears it (`Vm::forget_capture_walks`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn current_capture_slots(
        &self,
        frame: usize,
    ) -> Option<(crate::heap::EnvironmentRun, Option<Option<u32>>)> {
        let frame = &self.frames[frame];
        let cache = &frame.capture_cache;
        (cache.env == frame.env && cache.captured == frame.captured)
            .then_some(())
            .and(cache.slots)
            .map(|slots| (slots, cache.root))
    }

    /// `direct_capture` through the frame's cached innermost slots. The cache names the
    /// environment and whether it is the frame's own, and a collection clears it: while both are
    /// unchanged the walk ends at the same live cell, whose slot storage never moves.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn cached_direct_capture(&mut self, frame: usize, depth: u16, slot: u16) -> Option<Value> {
        self.cached_capture(frame, depth, slot, Self::owned_capture)
            .flatten()
    }

    /// `cached_direct_capture` that also answers a root projection's plain read
    /// (`plain_capture`), for the interpreter's reads, which take the value however held.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn cached_plain_capture(&mut self, frame: usize, depth: u16, slot: u16) -> Option<Value> {
        self.cached_capture(frame, depth, slot, Self::plain_capture)
            .flatten()
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn cached_capture<R>(
        &mut self,
        frame: usize,
        depth: u16,
        slot: u16,
        read: fn(&Self, crate::heap::EnvironmentRun, Option<Option<u32>>, u16) -> R,
    ) -> Option<R> {
        if depth != 0 {
            let (env, captured) = (self.frames[frame].env, self.frames[frame].captured);
            let (slots, root) = self.walked_capture_slots(env, captured, depth)?;
            return Some(read(self, slots, root, slot));
        }
        let (slots, root) = if let Some(current) = self.current_capture_slots(frame) {
            current
        } else {
            let (env, captured) = (self.frames[frame].env, self.frames[frame].captured);
            let (slots, root) = self.environment_capture_slots(env, captured, 0)?;
            self.frames[frame].capture_cache = CaptureCache {
                env: self.frames[frame].env,
                captured: self.frames[frame].captured,
                slots: Some(slots),
                root,
            };
            (slots, root)
        };
        Some(read(self, slots, root, slot))
    }

    #[cold]
    #[inline(never)]
    pub(super) fn walked_capture(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        depth: u16,
        slot: u16,
    ) -> Result<Value, JsError> {
        let env = self
            .owner_capture_env(owner, depth)
            .ok_or_else(|| JsError("invalid capture environment".into()))?;
        self.load_environment_binding(p, env, slot)
    }

    pub(in crate::vm) fn store_capture(
        &mut self,
        p: &ResidualProgram,
        owner: VarOwner,
        depth: u16,
        slot: u16,
        value: Value,
    ) -> Result<(), JsError> {
        let env = self
            .owner_capture_env(owner, depth)
            .ok_or_else(|| JsError("invalid capture environment".into()))?;
        if self.direct_store_environment(p, self.owner_view(owner).program(), env, slot, value) {
            return Ok(());
        }
        self.store_environment_binding(p, owner, env, slot, value)
    }
}
