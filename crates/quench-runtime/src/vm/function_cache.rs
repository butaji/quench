use super::program_store::grown_slot;
use super::*;

impl Vm {
    pub fn cached_functions(
        &self,
        program: ProgramId,
        id: u32,
    ) -> impl DoubleEndedIterator<Item = Value> + '_ {
        self.object_tables
            .function_values
            .get(&(program, id))
            .into_iter()
            .flatten()
            .filter_map(|handle| self.core.heap.weak_value(*handle))
    }

    #[quench_macros::test_visible]
    pub(super) fn cached_functions_in_environment(
        &self,
        program: ProgramId,
        id: u32,
        environment: Value,
    ) -> impl DoubleEndedIterator<Item = Value> + '_ {
        self.cached_functions(program, id).filter(move |function| {
            matches!(self.core.heap.function(*function), Some(FunctionRecord { env, .. }) if *env == environment)
        })
    }

    /// Records `value`, the closure of `program`'s function `function` a lane made, for an image's
    /// `ClosureOf(function)` recipe (`cached_functions`).
    pub fn record_closure(&mut self, program: ProgramId, function: u32, value: Value) {
        self.record_closure_handle(program, function, value);
    }

    /// Records `value`, the closure of `p`'s function `function` that a lane made from a recorded
    /// template, where `records_closure` says it must be findable: a closure nested deeper is never
    /// looked up, and recording each one a loop makes grows its entry until a collection.
    pub fn record_lane_closure(
        &mut self,
        p: &ResidualProgram,
        program: ProgramId,
        function: u32,
        value: Value,
    ) {
        if let Some(slot) = p.functions.get(function as usize)
            && self.records_closure_of(p, program, &slot.header(), function)
        {
            self.record_closure_handle(program, function, value);
        }
    }

    fn record_closure_handle(&mut self, program: ProgramId, function: u32, value: Value) {
        if self.core.heap.function(value).is_none() {
            return;
        }
        if let Some(handle) = self.core.heap.weak_handle(value) {
            self.object_tables
                .function_values
                .record((program, function), [handle]);
        }
    }

    /// Drops the cache's handles a collection freed, before their slots are reused. A minor
    /// collection frees only young cells, so it visits only the entries that hold one.
    #[quench_macros::test_visible]
    pub(super) fn prune_function_values(&mut self, full: bool) {
        let heap = &self.core.heap;
        let FunctionValues { entries, young } = &mut self.object_tables.function_values;
        let live = |entry: &mut Handles| {
            entry.retain(|handle| heap.weak_value(*handle).is_some());
            !entry.is_empty()
        };
        if full {
            entries.retain(|_, entry| live(entry));
            young.clear();
            return;
        }
        young.sort_unstable_by_key(|(program, id)| (program.raw(), *id));
        young.dedup();
        young.retain(|key| {
            let Some(entry) = entries.get_mut(key) else {
                return false;
            };
            if !live(entry) {
                entries.remove(key);
                return false;
            }
            entry.iter().any(|handle| {
                heap.weak_value(*handle)
                    .is_some_and(|value| !heap.is_old(value))
            })
        });
    }
}

/// A function's closures: nearly every function makes one (a Wasm module's table entries,
/// 20K on dotnet-aot-wasm), held in place without an allocation of its own.
pub(super) type Handles = smallvec::SmallVec<[WeakHandle; 1]>;

/// The closures each top-level function made, by weak handle, and the keys whose closures
/// may still be young: a minor collection prunes only those.
#[quench_macros::test_visible]
#[derive(Default)]
pub(super) struct FunctionValues {
    entries: FxHashMap<(ProgramId, u32), Handles>,
    young: Vec<(ProgramId, u32)>,
}

impl FunctionValues {
    /// Records `handles`, new closures of `key`, which are young until a collection promotes them.
    pub(super) fn record(
        &mut self,
        key: (ProgramId, u32),
        handles: impl IntoIterator<Item = WeakHandle>,
    ) {
        let entry = self.entries.entry(key).or_default();
        // Two paths can record the same closure, one right after the other (a lane's make-closure
        // over `Vm::closure`), so only the last handle is checked: a loop that makes a closure each
        // iteration must not scan every closure it made before (quadratic until a collection).
        for handle in handles {
            if entry.last() != Some(&handle) {
                entry.push(handle);
                self.young.push(key);
            }
        }
    }
}

/// The hoisted function declarations of each module instance (one `ProgramId`), by function id.
/// `Vm::instantiate_module_environment` makes each one, and the module body's own declaration of
/// it (the make-closure row at the root) finds it here. Weak, as `FunctionValues` holds closures: the
/// module environment's binding keeps each one alive while it holds it.
#[derive(Default)]
pub(super) struct ModuleFunctions {
    /// Indexed by `ProgramId`, then by function id: a slot is empty until its function is hoisted.
    instances: Vec<Vec<Option<WeakHandle>>>,
}

impl ModuleFunctions {
    pub(super) fn get(&self, program: ProgramId, id: u32) -> Option<WeakHandle> {
        self.instances
            .get(program.raw() as usize)?
            .get(id as usize)
            .copied()
            .flatten()
    }

    pub(super) fn contains(&self, program: ProgramId, id: u32) -> bool {
        self.get(program, id).is_some()
    }

    pub(super) fn set(&mut self, program: ProgramId, id: u32, handle: WeakHandle) {
        let functions = grown_slot(&mut self.instances, program.raw() as usize);
        *grown_slot(functions, id as usize) = Some(handle);
    }

    /// Every recorded function of every instance, by its handle.
    pub(super) fn iter(&self) -> impl Iterator<Item = (ProgramId, u32, WeakHandle)> + '_ {
        self.instances
            .iter()
            .enumerate()
            .flat_map(|(program, functions)| {
                functions
                    .iter()
                    .enumerate()
                    .filter_map(move |(id, handle)| {
                        Some((ProgramId::from_raw(program as u32), id as u32, (*handle)?))
                    })
            })
    }

    /// Keeps the functions `keep` accepts.
    pub(super) fn retain(&mut self, mut keep: impl FnMut(WeakHandle) -> bool) {
        for slot in self.instances.iter_mut().flatten() {
            if slot.is_some_and(|handle| !keep(handle)) {
                *slot = None;
            }
        }
    }

    /// Drops the instances of programs the VM reclaimed.
    pub(super) fn drop_programs(&mut self, reclaimed: &[ProgramId]) {
        for program in reclaimed {
            if let Some(functions) = self.instances.get_mut(program.raw() as usize) {
                functions.clear();
            }
        }
    }

    pub(super) fn clear(&mut self) {
        self.instances.clear();
    }
}

impl Vm {
    /// The hoisted function `id` of module instance `program`, if its instance made one that is
    /// still live.
    pub(super) fn module_function(&self, program: ProgramId, id: u32) -> Option<Value> {
        self.object_tables
            .module_functions
            .get(program, id)
            .and_then(|handle| self.core.heap.weak_value(handle))
    }

    /// Whether module instance `program` made hoisted function `id` at instantiation.
    pub fn is_module_function(&self, program: ProgramId, id: u32) -> bool {
        self.object_tables.module_functions.contains(program, id)
    }

    /// Whether the make-closure row of function `id` in frame `frame` is a module's hoisted
    /// declaration, which the frame's instance made at instantiation.
    pub(super) fn is_module_root_hoisted(
        &self,
        p: &ResidualProgram,
        frame: usize,
        id: u32,
    ) -> bool {
        p.is_module()
            && self.call_stack.frames[frame].function == crate::vm::ROOT_FUNCTION_ID
            && self.is_module_function(self.call_stack.frames[frame].program, id)
    }

    /// Records `function`, the hoisted function `id` that module instance `program` made.
    pub(super) fn record_module_function(&mut self, program: ProgramId, id: u32, function: Value) {
        let handle = self
            .heap
            .weak_handle(function)
            .expect("new closure is live");
        self.object_tables.module_functions.set(program, id, handle);
    }

    /// Drops the module functions' handles a collection freed, before their slots are reused.
    pub(super) fn prune_module_functions(&mut self) {
        let heap = &self.core.heap;
        self.object_tables
            .module_functions
            .retain(|handle| heap.weak_value(handle).is_some());
    }
}

impl std::ops::Deref for FunctionValues {
    type Target = FxHashMap<(ProgramId, u32), Handles>;
    fn deref(&self) -> &Self::Target {
        &self.entries
    }
}

impl std::ops::DerefMut for FunctionValues {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.entries
    }
}
