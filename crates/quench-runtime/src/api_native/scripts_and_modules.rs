//! Native context API: scripts and modules.

use super::*;

impl<'a> NativeContext<'a> {
    /// Apply Object.defineProperty semantics to a rooted descriptor.
    pub fn define_property_descriptor_rooted(
        &mut self,
        object: RootId,
        key: RootId,
        descriptor: RootId,
    ) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_define_descriptor(object, key, descriptor);
        self.completion(result)
    }

    /// Read an own property descriptor through the object's internal method.
    pub fn own_property_descriptor_rooted(
        &mut self,
        root: RootId,
        key: RootId,
    ) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_own_descriptor(root, key);
        self.completion(result)
    }

    /// Reject a host operation unavailable to the native image. The rejection
    /// remains visible to completion checks when guest code catches the error.
    pub fn native_execution_unavailable(&mut self, reason: &str) -> RootedError {
        self.vm.record_native_execution_rejection();
        RootedError::host(reason)
    }

    /// Evaluate named guest Script code in the active realm, without resetting roots.
    /// Caller lexical bindings and direct-eval grammar are not inherited.
    pub fn evaluate_script_rooted(
        &mut self,
        source: &str,
        name: &str,
    ) -> Result<RootId, RootedError> {
        let result = self.vm.evaluate_embedding_global_script(source, name);
        self.completion(result)
    }

    /// Create and initialize the active realm's mutable global lexical binding `name`, as a
    /// Script's top-level `let name = value` does: script code then resolves `name` to it
    /// ahead of the global object's property of that name.
    pub fn define_global_lexical_rooted(
        &mut self,
        name: &str,
        value: RootId,
    ) -> Result<(), RootedError> {
        self.vm
            .define_embedding_global_lexical(name, value)
            .map_err(|error| self.error(error))
    }

    /// Create a realm with fresh ECMAScript intrinsics and return its global object.
    pub fn create_realm_rooted(&mut self) -> Result<RootId, RootedError> {
        let result = self.vm.create_embedding_realm();
        self.completion(result)
    }

    /// Evaluate host Script source as a global Script of the realm owning `global`:
    /// its top-level lexical declarations persist in that realm.
    pub fn evaluate_script_in_realm_rooted(
        &mut self,
        global: RootId,
        source: &str,
        name: &str,
    ) -> Result<RootId, RootedError> {
        let result = self
            .vm
            .evaluate_embedding_script_in_realm(global, source, name);
        self.completion(result)
    }

    /// Compile a host wrapper in its target realm, retaining original-source positions.
    pub fn evaluate_specialized_script_in_realm_with_origin_rooted(
        &mut self,
        global: RootId,
        source: &str,
        name: &str,
        line_offset: u32,
        column_offset: u32,
    ) -> Result<RootId, RootedError> {
        let result = self
            .vm
            .evaluate_embedding_specialized_script_in_realm_with_origin(
                global,
                source,
                name,
                (line_offset, column_offset),
            );
        self.completion(result)
    }

    /// Compile host Script code once, preserving its original source positions.
    pub fn prepare_specialized_script_in_realm_with_origin(
        &mut self,
        global: RootId,
        source: &str,
        name: &str,
        line_offset: u32,
        column_offset: u32,
    ) -> Result<PreparedScript, RootedError> {
        self.vm
            .prepare_embedding_specialized_script_in_realm_with_origin(
                global,
                source,
                name,
                (line_offset, column_offset),
            )
            .map_err(|error| self.error(error))
    }

    /// Compile one logical Script. Its source identity persists across runs;
    /// realm-bound execution state is allocated independently on first use.
    pub fn compile_script_in_realm_with_origin(
        &mut self,
        global: RootId,
        source: &str,
        name: &str,
        line_offset: u32,
        column_offset: u32,
    ) -> Result<CompiledScript, RootedError> {
        self.vm
            .compile_embedding_script_in_realm(global, source, name, (line_offset, column_offset))
            .map_err(|error| self.error(error))
    }

    /// `compile_script_in_realm_with_origin` for host source the caller owns: the compiled
    /// Script keeps the string as its text, without a copy.
    pub fn compile_script_in_realm_with_origin_owned(
        &mut self,
        global: RootId,
        source: std::rc::Rc<String>,
        name: &str,
        line_offset: u32,
        column_offset: u32,
    ) -> Result<CompiledScript, RootedError> {
        self.vm
            .compile_embedding_owned_script_in_realm(
                global,
                source,
                name,
                (line_offset, column_offset),
            )
            .map_err(|error| self.error(error))
    }

    pub fn compiled_script_is_current(&self, script: &CompiledScript) -> bool {
        self.vm.compiled_script_is_current(script)
    }

    pub fn evaluate_compiled_script_in_realm_rooted(
        &mut self,
        global: RootId,
        script: &CompiledScript,
    ) -> Result<RootId, RootedError> {
        let result = self
            .vm
            .evaluate_embedding_compiled_script_in_realm(global, script);
        self.completion(result)
    }

    pub fn prepared_script_is_current(&self, prepared: &PreparedScript) -> bool {
        self.vm.prepared_script_is_current(prepared)
    }

    /// Evaluate shared code with fresh execution state and the target's intrinsics.
    pub fn evaluate_prepared_script_in_realm_rooted(
        &mut self,
        global: RootId,
        prepared: &PreparedScript,
    ) -> Result<RootId, RootedError> {
        let result = self
            .vm
            .evaluate_embedding_prepared_script_in_realm(global, prepared);
        self.completion(result)
    }

    /// Compile a host-owned TypeScript Script with an explicit source origin.
    /// This is distinct from eval, whose grammar remains JavaScript.
    pub fn evaluate_typescript_script_with_origin_rooted(
        &mut self,
        source: &str,
        name: &str,
        line_offset: u32,
        column_offset: u32,
        keep_records: bool,
    ) -> Result<RootId, RootedError> {
        let result = self.vm.evaluate_embedding_typescript_script_with_origin(
            source,
            name,
            Some((line_offset, column_offset)),
            keep_records,
        );
        self.completion(result)
    }

    /// `evaluate_specialized_script_with_origin_rooted` for host source the caller owns, as the
    /// classic form (`keep_records` false), the entry (`keep_records`) or TypeScript (`typescript`),
    /// which keeps the string as the program's text instead of a copy of it.
    pub fn evaluate_owned_script_with_origin_rooted(
        &mut self,
        source: std::rc::Rc<String>,
        name: &str,
        line_offset: u32,
        column_offset: u32,
        keep_records: bool,
        typescript: bool,
    ) -> Result<RootId, RootedError> {
        let result = self.vm.evaluate_embedding_owned_script_with_origin(
            source,
            name,
            (line_offset, column_offset),
            keep_records,
            typescript,
        );
        self.completion(result)
    }

    /// `evaluate_specialized_script_with_origin_rooted` for an application's entry, whose
    /// functions keep their compiled records instead of compiling again on first call.
    pub fn evaluate_entry_script_with_origin_rooted(
        &mut self,
        source: &str,
        name: &str,
        line_offset: u32,
        column_offset: u32,
    ) -> Result<RootId, RootedError> {
        let result = self.vm.evaluate_embedding_entry_script_with_origin(
            source,
            name,
            Some((line_offset, column_offset)),
        );
        self.completion(result)
    }

    /// Compile host-wrapped source with an explicit original-source origin.
    /// The offsets remove wrapper lines and its first-line UTF-16 columns from
    /// compiler-owned locations and diagnostic excerpts, not executable code.
    pub fn evaluate_specialized_script_with_origin_rooted(
        &mut self,
        source: &str,
        name: &str,
        line_offset: u32,
        column_offset: u32,
    ) -> Result<RootId, RootedError> {
        let result = self.vm.evaluate_embedding_specialized_script_with_origin(
            source,
            name,
            Some((line_offset, column_offset)),
        );
        self.completion(result)
    }

    /// Compile and evaluate a host wrapper `prefix + body + suffix` whose body is static
    /// host text (an embedded library module): the program retains the body instead of a
    /// copy of the wrapped source, and positions start at the wrapper origin.
    pub fn evaluate_specialized_static_body_rooted(
        &mut self,
        prefix: &str,
        body: &'static str,
        suffix: &str,
        name: &str,
    ) -> Result<RootId, RootedError> {
        self.evaluate_library_body(
            prefix,
            crate::bytecode::SourceText::Static(body),
            suffix,
            name,
        )
    }

    pub(super) fn evaluate_library_body(
        &mut self,
        prefix: &str,
        body: crate::bytecode::SourceText,
        suffix: &str,
        name: &str,
    ) -> Result<RootId, RootedError> {
        let result = self
            .vm
            .prepare_embedding_library_body_kept(prefix, body, suffix, name)
            .and_then(|prepared| self.vm.evaluate_embedding_prepared_script(&prepared));
        self.completion(result)
    }

    pub fn parse_json_rooted(&mut self, source: &str) -> Result<RootId, RootedError> {
        let result = self.vm.parse_embedding_json(source);
        self.completion(result)
    }

    /// Serialize through the intrinsic JSON operation, preserving toJSON,
    /// property access, cycles, BigInt failures and original guest exceptions.
    pub fn stringify_json_rooted(&mut self, value: RootId) -> Result<RootId, RootedError> {
        let result = self.vm.stringify_embedding_json(value);
        self.completion(result)
    }

    /// How V8 shows a value in a DataCloneError, without side effects.
    pub fn clone_description_rooted(&mut self, value: RootId) -> String {
        match self.vm.root_value(value) {
            Some(value) => self.vm.clone_description(value),
            None => String::new(),
        }
    }

    pub fn is_module(&mut self) -> Result<bool, RootedError> {
        self.vm
            .embedding_program()
            .map(|program| program.is_module())
            .map_err(|error| self.error(error))
    }

    pub fn evaluate_module_sync_rooted(
        &mut self,
        module: &crate::ModuleSource,
    ) -> Result<SynchronousModule<RootId>, RootedError> {
        let outcome = self
            .vm
            .evaluate_module_sync(module)
            .map_err(|error| self.error(error))?;
        Ok(match outcome {
            SynchronousModule::Namespace(value) => {
                SynchronousModule::Namespace(self.scoped_value(value))
            }
            SynchronousModule::AsyncGraph => SynchronousModule::AsyncGraph,
            SynchronousModule::Evaluating => SynchronousModule::Evaluating,
        })
    }

    /// Evaluate an already-evaluated synchronous module again from `module`'s source and
    /// deliver the new namespace to `accept_callbacks`. The prior record is restored when
    /// evaluation or a callback throws; `None` means the module is not an evaluated
    /// synchronous graph this operation can replace.
    pub fn replace_module_sync_rooted(
        &mut self,
        module: &crate::ModuleSource,
        accept_callbacks: &[ModuleAcceptCallback],
    ) -> Result<Option<RootId>, RootedError> {
        if !self.vm.begin_module_replacement(module) {
            return Ok(None);
        }
        let namespace = match self.vm.evaluate_module_sync(module) {
            Ok(SynchronousModule::Namespace(namespace)) => self.scoped_value(namespace),
            Ok(SynchronousModule::AsyncGraph | SynchronousModule::Evaluating) => {
                self.vm.rollback_module_replacement(&module.name);
                return Ok(None);
            }
            Err(error) => {
                let error = self.error(error);
                self.vm.rollback_module_replacement(&module.name);
                return Err(error);
            }
        };
        let delivered = self.deliver_module_namespace(namespace, accept_callbacks);
        match delivered {
            Ok(()) => {
                self.vm.commit_module_replacement(&module.name);
                Ok(Some(namespace))
            }
            Err(error) => {
                self.vm.rollback_module_replacement(&module.name);
                Err(error)
            }
        }
    }

    pub(super) fn deliver_module_namespace(
        &mut self,
        namespace: RootId,
        accept_callbacks: &[ModuleAcceptCallback],
    ) -> Result<(), RootedError> {
        let receiver = self.undefined();
        for callback in accept_callbacks {
            let argument = match &callback.arguments {
                ModuleAcceptArguments::Namespace => namespace,
                ModuleAcceptArguments::NamespaceArray {
                    length,
                    updated_indices,
                } => {
                    let mut values = vec![receiver; *length];
                    for &index in updated_indices {
                        *values.get_mut(index).ok_or_else(|| {
                            RootedError::host(
                                "module accept callback index exceeds its array length",
                            )
                        })? = namespace;
                    }
                    self.array_rooted(&values)?
                }
            };
            let result = self.call_rooted(callback.callback, receiver, &[argument]);
            if argument != namespace {
                self.release_root(argument);
            }
            let result = result?;
            self.release_root(result);
        }
        Ok(())
    }

    /// Add a constant export while retaining a namespace's original live bindings.
    pub fn module_namespace_with_export_rooted(
        &mut self,
        namespace: RootId,
        name: &str,
        value: RootId,
    ) -> Result<RootId, RootedError> {
        let result = self
            .vm
            .module_namespace_with_export_rooted(namespace, name, value);
        self.completion(result)
    }

    /// Build and execute a `ResidualProgram` sharing the active VM's atom table.
    pub fn compile_and_execute_program_rooted<E>(
        &mut self,
        name: &str,
        build: impl FnOnce(&mut crate::ProgramBuilder<'_>) -> Result<(), E>,
    ) -> Result<Result<RootId, E>, RootedError> {
        match self.vm.build_embedding_residual_program(name, build) {
            Ok(Ok(val)) => Ok(Ok(self.scoped_value(val))),
            Ok(Err(err)) => Ok(Err(err)),
            Err(err) => Err(self.error(err)),
        }
    }
}
