//! Native context API: scope roots.

use super::*;

impl<'a> NativeContext<'a> {
    pub fn execution_mode(&self) -> crate::ExecutionMode {
        self.vm.execution_mode()
    } // a host's worker inherits it

    /// An owned cancellation handle for a native operation; no Vm reference escapes.
    pub fn execution_interrupt_handle(&self) -> crate::ExecutionInterrupt {
        self.vm.execution_interrupt_handle()
    }

    /// Register an idempotent native wakeup while a host operation is blocked.
    /// Keep the strong callback until the wait ends; the Core stores only a Weak.
    pub fn register_termination_waker(&self, wake: &std::sync::Arc<dyn Fn() + Send + Sync>) {
        self.vm
            .execution_interrupt_handle()
            .register_termination_waker(wake)
    }

    /// Propagate host cancellation as the same uncatchable completion as bytecode.
    pub fn check_execution_interrupt(&mut self) -> Result<(), RootedError> {
        self.vm
            .check_execution_interrupt()
            .map_err(|error| self.error(error))
    }

    pub fn heap_memory_composition(&self) -> crate::HeapMemoryComposition {
        self.vm.embedding_heap_memory_composition()
    }

    /// A callback's context. Its root list comes from the pool `Drop` returns lists to, so
    /// the pool stays as deep as the native calls nested at once.
    pub(crate) fn with_new_target(vm: &'a mut Vm, new_target: Option<Value>) -> Self {
        let roots = vm.call_stack.native_root_lists.pop().unwrap_or_default();
        let scoped_height = vm.scoped_root_height();
        Self {
            vm,
            roots,
            scoped_height,
            new_target,
        }
    }

    /// A root in this callback's scope naming the same value as `root`, which may be a
    /// promoted root the host releases separately.
    pub fn scope_root(&mut self, root: RootId) -> Option<RootId> {
        self.vm
            .root_value(root)
            .map(|value| self.scoped_value(value))
    }

    /// `new.target` of the running host callback: `Some` only while it is constructed.
    pub fn new_target_rooted(&mut self) -> Option<RootId> {
        self.new_target.map(|value| self.scoped_value(value))
    }

    /// Where the roots this callback scope makes next begin; a later
    /// [`release_roots_since`](Self::release_roots_since) closes a nested scope at it.
    pub fn root_scope_mark(&self) -> RootScopeMark {
        RootScopeMark {
            listed: self.roots.len(),
            scoped: self.vm.scoped_root_height(),
        }
    }

    /// Release the roots created after `mark`, except `keep`, which move to the
    /// enclosing scope (an escaped handle).
    pub fn release_roots_since(&mut self, mark: RootScopeMark, keep: &[RootId]) {
        self.vm.release_root_scope_keeping(mark.scoped, keep);
        if mark.listed >= self.roots.len() {
            return;
        }
        let created = self.roots.split_off(mark.listed);
        for root in created {
            if keep.contains(&root) {
                self.roots.push(root);
            } else {
                self.vm.release_root(root);
            }
        }
    }

    pub(crate) fn scoped_value(&mut self, value: Value) -> RootId {
        self.vm.root_scoped(value)
    }

    pub(super) fn completion(
        &mut self,
        result: Result<Value, JsError>,
    ) -> Result<RootId, RootedError> {
        match result {
            Ok(value) => Ok(self.scoped_value(value)),
            Err(error) => Err(self.error(error)),
        }
    }

    /// Whether each of `builtins` is the realm's own method (`Vm::embedding_builtins_intact`).
    pub fn builtins_intact(&mut self, builtins: &[IntactBuiltin]) -> bool {
        self.vm.embedding_builtins_intact(builtins)
    }

    /// Apply the shared object integrity operation, including Proxy traps.
    pub fn prevent_extensions_rooted(&mut self, object: RootId) -> Result<bool, RootedError> {
        let result = self.vm.embedding_prevent_extensions(object);
        result.map_err(|error| self.error(error))
    }

    /// Whether a name was an own global property in the sealed host bootstrap.
    pub fn has_startup_global_name(&self, name: &str) -> bool {
        self.vm.has_startup_global_name(name)
    }

    /// A proxy's original target, including null for a revoked proxy, without traps.
    pub fn proxy_target_rooted(&mut self, root: RootId) -> Result<Option<RootId>, RootedError> {
        let result = self.vm.embedding_proxy_target(root);
        let value = result.map_err(|error| self.error(error))?;
        Ok(value.map(|value| self.scoped_value(value)))
    }

    /// The immutable display name of an ordinary function, without public getters.
    pub fn original_function_name_rooted(
        &mut self,
        root: RootId,
    ) -> Result<Option<RootId>, RootedError> {
        let result = self.vm.embedding_original_function_name(root);
        let name = result.map_err(|error| self.error(error))?;
        Ok(name.map(|name| self.string_units_rooted(&name.units().to_vec())))
    }

    /// Original base-constructor name, independent of mutable public properties.
    pub fn constructed_name_rooted(&mut self, root: RootId) -> Result<Option<RootId>, RootedError> {
        let result = self.vm.embedding_constructed_name(root);
        let name = result.map_err(|error| self.error(error))?;
        Ok(name.map(|name| self.string_units_rooted(&name.units().to_vec())))
    }

    /// Constructor display from creation identity and safe prototype data.
    pub fn constructor_name_rooted(&mut self, root: RootId) -> Result<Option<RootId>, RootedError> {
        let result = self.vm.embedding_constructor_name(root);
        let name = result.map_err(|error| self.error(error))?;
        Ok(name.map(|name| self.string_units_rooted(&name.units().to_vec())))
    }

    /// Test an internal-slot brand without invoking guest getters or proxy traps.
    /// Create an opaque, non-owning native address wrapper. Core never dereferences
    /// the address; the embedding retains ownership of its native allocation.
    pub fn external_rooted(&mut self, address: usize) -> Result<RootId, RootedError> {
        let result = self.vm.create_embedding_external(address);
        self.completion(result)
    }

    pub fn external_address_rooted(&self, value: RootId) -> Option<usize> {
        self.vm.embedding_external_address(value)
    }

    pub fn has_builtin_brand_rooted(
        &mut self,
        root: RootId,
        brand: BuiltinBrand,
    ) -> Result<bool, RootedError> {
        let result = self.vm.embedding_has_builtin_brand(root, brand);
        result.map_err(|error| self.error(error))
    }

    /// Copy builtin internal data without invoking guest properties or proxy traps.
    pub fn builtin_data_rooted(
        &mut self,
        root: RootId,
    ) -> Result<Option<BuiltinData>, RootedError> {
        let result = self.vm.embedding_builtin_data(root);
        let data = result.map_err(|error| self.error(error))?;
        Ok(data.map(|data| data.map_values(|value| self.scoped_value(value))))
    }

    /// Capture actual JavaScript source frames independently of Error hooks and stack limits.
    pub fn source_stack_frames(&mut self, limit: usize) -> Vec<SourceStackFrame> {
        self.vm.embedding_source_stack_frames(limit)
    }

    /// The genuine caller's first-line expression from admitted source metadata.
    /// This neither reads source files nor invokes guest stack accessors.
    pub fn caller_source_expression(&mut self) -> Option<String> {
        self.vm.embedding_caller_source_expression()
    }

    /// Compiler-owned source names of live JavaScript callers, nearest first.
    /// This reads frame metadata without evaluating guest stack accessors.
    pub fn call_stack_source_names(&self) -> Vec<String> {
        self.vm.embedding_call_stack_source_names()
    }

    /// Emit a memory census snapshot when this build enables `profile-memory`.
    /// Record the realm's intrinsics as they are now, before any script code runs.
    pub fn seal_startup_intrinsics(&mut self) {
        self.vm.seal_startup_intrinsics();
    }

    /// Run `build` with every sealed intrinsic at its startup descriptor, then give the
    /// script's own descriptors back, so builtin loading never observes a script's mutation.
    pub fn with_startup_intrinsics<T>(
        &mut self,
        build: impl FnOnce(&mut Self) -> Result<T, RootedError>,
    ) -> Result<T, RootedError> {
        let entered = self
            .vm
            .embedding_program()
            .and_then(|program| self.vm.enter_startup_intrinsics(&program));
        entered.map_err(|error| self.error(error))?;
        let built = build(self);
        let left = self
            .vm
            .embedding_program()
            .and_then(|program| self.vm.leave_startup_intrinsics(&program));
        let left = left.map_err(|error| self.error(error));
        let value = built?;
        left?;
        Ok(value)
    }

    #[cfg(feature = "profile-memory")]
    pub fn profile_memory_checkpoint(&self, phase: &str) {
        self.vm.report_memory_if_enabled(phase);
    }

    pub fn rooted_value(&self, root: RootId) -> Option<Value> {
        self.vm.root_value(root)
    }

    /// The number of collections so far. Host weak references can only have died when it
    /// changed, so a host prunes its weak tables when it does instead of on a timer.
    pub fn collection_epoch(&self) -> u64 {
        self.vm.embedding_collection_epoch()
    }

    pub fn call_rooted(
        &mut self,
        callee: RootId,
        receiver: RootId,
        args: &[RootId],
    ) -> Result<RootId, RootedError> {
        let result = self.vm.call_rooted(callee, receiver, args);
        self.completion(result)
    }

    pub fn retain(&mut self, root: RootId) -> Result<RootId, RootedError> {
        let value = self
            .vm
            .embedding_value(root)
            .map_err(|error| self.error(error))?;
        Ok(self.vm.root(value))
    }

    /// Construct through the core; returned roots follow this callback's scope.
    pub fn construct_rooted(
        &mut self,
        callee: RootId,
        new_target: RootId,
        args: &[RootId],
    ) -> Result<RootId, RootedError> {
        let result = self.vm.construct_rooted(callee, new_target, args);
        self.completion(result)
    }

    pub fn release_root(&mut self, root: RootId) -> bool {
        self.vm.release_root(root)
    }

    /// Runs `step` and then releases the roots it created, so a long host call made of steps
    /// that store their results in the heap (a bootstrap's installers) holds only one step's
    /// handles at a time. On failure they stay, as the error's exception root must.
    pub fn scoped(
        &mut self,
        step: impl FnOnce(&mut Self) -> Result<(), RootedError>,
    ) -> Result<(), RootedError> {
        let mark = self.roots.len();
        let scoped = self.vm.scoped_root_height();
        step(self)?;
        self.vm.release_root_scope(scoped);
        for root in self.roots.drain(mark..) {
            self.vm.release_root(root);
        }
        Ok(())
    }

    pub fn collect(&mut self) -> Result<(), RootedError> {
        let program = self
            .vm
            .embedding_program()
            .map_err(|error| self.error(error))?;
        self.vm.collect_now(&program);
        Ok(())
    }

    pub fn throw(&mut self, exception: RootId) -> RootedError {
        match self.vm.embedding_value(exception) {
            Ok(value) => self.error(JsError::thrown(value, "host callback threw".into())),
            Err(error) => self.error(error),
        }
    }

    pub(crate) fn finish(&mut self, result: Result<RootId, RootedError>) -> Result<Value, JsError> {
        match result {
            Ok(root) => self.vm.embedding_value(root),
            Err(error) => Err(self.finish_error(error)),
        }
    }
}
