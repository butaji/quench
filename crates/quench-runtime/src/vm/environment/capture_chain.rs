//! Vm environment: capture chain.

use super::*;

impl Vm {
    /// The environment `depth` function layers out from an activation's captures
    /// (`owner_capture_env`), from its environment `env`, which is its own when `captured`.
    pub fn environment_capture_env(&self, env: Value, captured: bool, depth: u16) -> Option<Value> {
        let mut env = if captured {
            match self.heap.reachable_environment(env)? {
                crate::heap::EnvironmentRecord { parent, .. } => *parent,
            }
        } else {
            env
        };
        env = self.skip_with_environment_layers(env)?;
        for _ in 0..depth {
            env = match self.heap.reachable_environment(env)? {
                crate::heap::EnvironmentRecord { parent, .. } => *parent,
            };
            env = self.skip_with_environment_layers(env)?;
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
            if *function != u32::MAX {
                debug_assert!(scope.with_objects().is_empty());
                break;
            }
            // Only a slotless, non-eval layer can be a lexical-this wrapper, so its dynamic
            // bindings are read only after those field checks pass.
            let lexical_this_wrapper = !scope.root_eval_scope() && slots.is_empty() && {
                let dynamic_bindings = self.heap.environment_bindings(env)?;
                dynamic_bindings.is_empty()
                    || (dynamic_bindings.len() == 1
                        && dynamic_bindings[0].0 == self.runtime_atoms.lexical_this)
            };
            if scope.with_objects().is_empty() && !lexical_this_wrapper {
                break;
            }
            env = *parent;
        }
        Some(env)
    }

    #[inline(always)]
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
    #[inline(always)]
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
    #[inline(always)]
    pub fn owned_capture(
        &self,
        slots: &crate::heap::EnvironmentSlots,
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
    #[inline(always)]
    pub fn plain_capture(
        &self,
        slots: &crate::heap::EnvironmentSlots,
        root: Option<Option<u32>>,
        slot: u16,
    ) -> Option<Value> {
        use crate::bytecode::RootSlotRule;
        let Some(program) = root else {
            return self.slot_binding(slots, slot);
        };
        let owner = program.map_or(self.active_program, super::super::ProgramId::from_raw);
        match self.programs.root_slot(owner, slot) {
            RootSlotRule::Binding => self.slot_binding(slots, slot),
            RootSlotRule::GlobalLexical(atom) => {
                match self.realm.global_lexical_bindings.get(&atom) {
                    Some(value) => (!value.is_deleted()).then_some(*value),
                    None => self.slot_binding(slots, slot),
                }
            }
            RootSlotRule::GlobalVar(atom) if self.direct_eval_var_program != Some(owner) => {
                self.plain_named_get(self.realm.globals, atom)
            }
            RootSlotRule::GlobalVar(_) | RootSlotRule::Import => None,
        }
    }

    /// The program of a root environment whose slots are not all the bindings, or `None` for any other environment.
    fn capture_root_program(
        &self,
        function: u32,
        scope: &crate::heap::EnvironmentScopeRef,
    ) -> Option<Option<u32>> {
        (function == super::super::ROOT_FUNCTION_ID)
            .then(|| scope.program())
            .filter(|program| {
                !self.programs.root_slots_are_bindings(
                    program.map_or(self.active_program, super::super::ProgramId::from_raw),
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
    ) -> Option<(&crate::heap::EnvironmentSlots, Option<Option<u32>>)> {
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
                let root = self.capture_root_program(*function, scope);
                return Some((slots, root));
            }
            remaining -= 1;
            cell = self.heap.environment(*parent)?;
        }
    }

    /// Links each function environment's dense storage on the walk from `env` to `depth` to
    /// its parent's (`EnvironmentSlots::link`), for an activation's later outer captures
    /// (`Reads::of_captures`): only where both are function environments other than a
    /// root, whose dense slots a capture walk reads as they are.
    #[inline(never)]
    pub fn link_capture_chain(&self, env: Value, depth: u16) {
        let epoch = self.heap.collection_epoch();
        let function_storage = |cell: Option<&crate::heap::EnvironmentRecord>| match cell {
            Some(crate::heap::EnvironmentRecord {
                parent,
                function,
                slots,
                ..
            }) if *function != u32::MAX && *function != super::super::ROOT_FUNCTION_ID => {
                slots.dense_storage().map(|storage| (*parent, storage))
            }
            _ => None,
        };
        let Some((mut parent, mut storage)) = function_storage(self.heap.environment(env)) else {
            return;
        };
        for _ in 0..depth {
            let Some((next_parent, parent_storage)) =
                function_storage(self.heap.environment(parent))
            else {
                return;
            };
            // SAFETY: both are dense storages of live heap environments in this collection.
            unsafe { crate::heap::EnvironmentSlots::link(storage, parent_storage, epoch) };
            (parent, storage) = (next_parent, parent_storage);
        }
    }

    /// `slot` at the end of a capture walk `walked_capture_slots` remembers, when that end is
    /// a function environment holding the slot densely; `None` leaves the read to the walk.
    #[inline(always)]  // AUDIT(TOD-2538 #7) open work order (do it, then delete this comment; never delete it unfixed): delete the per-use gc epoch compare here; clear the capture walks in Vm::collect_inner (vm/gc.rs) so a hit needs no gc check.
    pub fn remembered_capture(
        &self,
        env: Value,
        captured: bool,
        depth: u16,
        slot: u16,
    ) -> Option<Value> {
        let walk = &self.capture_walks[capture_walk_index(env, depth)?];
        if walk.depth != depth
            || walk.cache.env != env
            || walk.cache.captured != captured
            || walk.cache.epoch != self.cache_epochs.gc
            || walk.cache.slots.is_null()
            || walk.cache.root.is_some()
        {
            return None;
        }
        // SAFETY: as `walked_capture_slots`: the walk ends at a live cell this collection.
        unsafe { &*walk.cache.slots }
            .dense()?
            .dense_plain(usize::from(slot))
    }

    /// `environment_capture_slots` through the walks it remembers (`capture_walks`): a walk
    /// from the same environment, equally its own or not, to the same depth in the same
    /// collection ends at the same live cell, whose slot storage never moves.
    #[inline(always)]  // AUDIT(TOD-2538 #7) open work order (do it, then delete this comment; never delete it unfixed): delete the per-use gc epoch compare here; clear the capture walks in Vm::collect_inner (vm/gc.rs) so a hit needs no gc check.
    pub fn walked_capture_slots(
        &mut self,
        env: Value,
        captured: bool,
        depth: u16,
    ) -> Option<(*const crate::heap::EnvironmentSlots, Option<Option<u32>>)> {
        let epoch = self.cache_epochs.gc;
        let index = capture_walk_index(env, depth)?;
        let walk = &self.capture_walks[index];
        if walk.depth == depth
            && walk.cache.env == env
            && walk.cache.captured == captured
            && walk.cache.epoch == epoch
            && !walk.cache.slots.is_null()
        {
            #[cfg(feature = "profile-lane-exits")]
            super::super::lane_exits::capture(super::super::lane_exits::CaptureEvent::WalkHit);
            return Some((walk.cache.slots, walk.cache.root));
        }
        self.refill_capture_walk(index, env, captured, depth, epoch)
    }

    /// Resolves the capture slots of `env` at `depth` on a walk-cache miss, and stores them in walk
    /// `index` for the current epoch.
    fn refill_capture_walk(
        &mut self,
        index: usize,
        env: Value,
        captured: bool,
        depth: u16,
        epoch: u64,
    ) -> Option<(*const crate::heap::EnvironmentSlots, Option<Option<u32>>)> {
        #[cfg(feature = "profile-lane-exits")]
        {
            let walk = &self.capture_walks[index];
            super::super::lane_exits::capture(super::super::lane_exits::CaptureEvent::WalkMiss);
            super::super::lane_exits::record_detail(format!(
                "capture miss empty={} same_epoch={} same_env={} same_depth={} same_captured={} requested_depth={depth}",
                walk.cache.slots.is_null(),
                walk.cache.epoch == epoch,
                walk.cache.env == env,
                walk.depth == depth,
                walk.cache.captured == captured,
            ));
        }
        let (slots, root) = self.environment_capture_slots(env, captured, depth)?;
        #[cfg(feature = "profile-lane-exits")]
        eprintln!(
            "capture-resolved {:p} {epoch} {} {depth} {captured}",
            self.capture_walks.as_ptr(),
            env.to_bits()
        );
        let slots: *const crate::heap::EnvironmentSlots = slots;
        self.capture_walks[index] = CaptureWalk {
            depth,
            cache: CaptureCache {
                env,
                captured,
                epoch,
                slots,
                root,
            },
        };
        Some((slots, root))
    }

    /// The frame's cached innermost slots and root program while the cache is current
    /// (`cached_direct_capture`).
    #[inline(always)]  // AUDIT(TOD-2538 #7) open work order (do it, then delete this comment; never delete it unfixed): delete the per-use gc epoch compare here; clear the frame capture caches in Vm::collect_inner (vm/gc.rs) so a hit needs no gc check.
    pub fn current_capture_slots(
        &self,
        frame: usize,
    ) -> Option<(*const crate::heap::EnvironmentSlots, Option<Option<u32>>)> {
        let frame = &self.frames[frame];
        let cache = &frame.capture_cache;
        (cache.env == frame.env
            && cache.captured == frame.captured
            && cache.epoch == self.cache_epochs.gc
            && !cache.slots.is_null())
        .then_some((cache.slots, cache.root))
    }

    /// `direct_capture` through the frame's cached innermost slots. The cache names the
    /// environment, whether it is the frame's own, and the collection it was taken in: while
    /// all three are unchanged the walk ends at the same live cell, whose slot storage never
    /// moves.
    #[inline(always)]
    pub fn cached_direct_capture(&mut self, frame: usize, depth: u16, slot: u16) -> Option<Value> {
        self.cached_capture(frame, depth, slot, Self::owned_capture)
            .flatten()
    }

    /// `cached_direct_capture` that also answers a root projection's plain read
    /// (`plain_capture`), for the interpreter's reads, which take the value however held.
    #[inline(always)]
    pub fn cached_plain_capture(&mut self, frame: usize, depth: u16, slot: u16) -> Option<Value> {
        self.cached_capture(frame, depth, slot, Self::plain_capture)
            .flatten()
    }

    #[inline(always)]
    pub(super) fn cached_capture<R>(
        &mut self,
        frame: usize,
        depth: u16,
        slot: u16,
        read: fn(&Self, &crate::heap::EnvironmentSlots, Option<Option<u32>>, u16) -> R,
    ) -> Option<R> {
        if depth != 0 {
            let (env, captured) = (self.frames[frame].env, self.frames[frame].captured);
            let (slots, root) = self.walked_capture_slots(env, captured, depth)?;
            // SAFETY: as `walked_capture_slots`: the walk ends at a live cell this collection.
            return Some(read(self, unsafe { &*slots }, root, slot));
        }
        let (slots, root) = if let Some(current) = self.current_capture_slots(frame) {
            current
        } else {
            let epoch = self.cache_epochs.gc;
            let (env, captured) = (self.frames[frame].env, self.frames[frame].captured);
            let (slots, root) = self.environment_capture_slots(env, captured, 0)?;
            let slots: *const crate::heap::EnvironmentSlots = slots;
            self.frames[frame].capture_cache = CaptureCache {
                env: self.frames[frame].env,
                captured: self.frames[frame].captured,
                epoch,
                slots,
                root,
            };
            (slots, root)
        };
        // SAFETY: see above; the pointer was taken from the frame's current environment.
        Some(read(self, unsafe { &*slots }, root, slot))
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
