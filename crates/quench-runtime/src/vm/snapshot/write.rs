//! The VM's snapshot writer: each section of a snapshot in the order `write_snapshot`
//! writes it, and the check that refuses a snapshot taken while work runs or waits.

use super::*;

impl Vm {
    /// The VM as a snapshot, which `restore_snapshot` makes again in a new VM. Refused while
    /// anything runs or waits: a frame, a job, a module load or an embedder's script.
    pub(crate) fn write_snapshot(
        &self,
        write_host: impl FnOnce(&dyn Host, &mut crate::SnapshotWriter<'_>) -> Result<(), String>,
    ) -> SnapshotResult<Vec<u8>> {
        #[cfg(feature = "native-execution")]
        if self.native.program_resolver.is_some() {
            return Err(SnapshotError::unsupported(
                "a runtime native source resolver",
            ));
        }
        self.snapshot_field_guard();
        if let Some(what) = self.running_work() {
            return Err(SnapshotError::unsupported(what));
        }
        let mut writer = Writer::new();
        self.write_atoms_and_heap(&mut writer)?;
        self.write_realm(&mut writer)?;
        self.write_runtime_tables(&mut writer)?;
        self.write_shapes_and_symbols(&mut writer)?;
        self.write_functions_and_modules(&mut writer, write_host)?;
        Ok(writer.finish())
    }

    /// Writes the header flags, the atom table, and the heap.
    fn write_atoms_and_heap(&self, mut writer: &mut Writer) -> SnapshotResult<()> {
        let Self {
            specialized,
            proto,
            atom,
            heap,
            ..
        } = self;
        writer.bool(*specialized);
        writer.value(proto.main_realm);
        // Atoms first: the programs decode against the restored sequence.
        writer.len(atom.text.len());
        atom.text.iter().for_each(|name| writer.str(name));
        writer.len(atom.sequence.appended_len());
        // Each appended name with its text hash, which a restore indexes it by instead of
        // hashing it again: the hash is a function of the text alone.
        for offset in 0..atom.sequence.appended_len() {
            let name = atom.sequence.appended(offset);
            name.write_snapshot(&mut writer);
            writer.u32(name.units().text_hash());
        }
        heap.write_snapshot(&mut writer)?;
        Ok(())
    }

    /// Writes the realm's globals and lexical state, the builtin prototypes, and the promise state.
    fn write_realm(&self, mut writer: &mut Writer) -> SnapshotResult<()> {
        let Self { realm, .. } = self;
        let Realm {
            globals,
            global_lexical_declarations,
            global_lexical_bindings,
            immutable_global_lexical_bindings,
            global_lexical_states,
            parked,
            intrinsics,
            jobs: _,
            template_objects,
            promise,
        } = realm;
        writer.value(*globals);
        global_lexical_declarations.snap(&mut writer)?;
        global_lexical_bindings.snap(&mut writer)?;
        immutable_global_lexical_bindings.snap(&mut writer)?;
        global_lexical_states.snap(&mut writer)?;
        parked.snap(&mut writer)?;
        intrinsics.snap(&mut writer)?;
        template_objects.snap(&mut writer)?;
        promise.write_snapshot(&mut writer)?;
        macro_rules! write_prototypes {
            ($($field:ident),*) => { $( writer.value(self.proto.$field); )* };
        }
        builtin_prototypes!(write_prototypes);
        self.proto
            .typed_arrays
            .iter()
            .for_each(|proto| writer.value(*proto));
        Ok(())
    }

    /// Writes the native table, kept atom strings, startup intrinsics, and the programs.
    fn write_runtime_tables(&self, mut writer: &mut Writer) -> SnapshotResult<()> {
        let Self {
            native,
            startup_intrinsics,
            scope,
            programs,
            ..
        } = self;
        native.table.snap(&mut writer)?;
        self.heap
            .kept_atom_strings()
            .collect::<Vec<_>>()
            .snap(&mut writer)?;
        startup_intrinsics.write_snapshot(&mut writer)?;
        writer.bool(scope.with_entered);
        programs.write_snapshot(&mut writer)?;
        Ok(())
    }

    /// Writes the shape table, the symbol registries, the fixed atoms, and the descriptors.
    fn write_shapes_and_symbols(&self, mut writer: &mut Writer) -> SnapshotResult<()> {
        let Self {
            shapes,
            shape,
            well_known_symbols,
            atom,
            descriptors,
            ..
        } = self;
        // The shape table and its transition index as they stand: fixed-width records and raw
        // slots, which a restore copies back with no shape made again.
        writer.records(shapes.iter().map(snap_impls::shape_record));
        shape.constructors.snap(&mut writer)?;
        shape.accessors.snap(&mut writer)?;
        writer.u64s(shape.transitions.slots());
        shape_lookup::owned_dictionaries(shapes).snap(&mut writer)?;
        atom.symbol_registry.snap(&mut writer)?;
        well_known_symbols.snap(&mut writer)?;
        for fixed in [
            atom.length,
            atom.prototype,
            atom.to_fixed,
            atom.to_precision,
        ] {
            writer.u32(fixed);
        }
        atom.runtime.snap(&mut writer)?;
        descriptors.snap(&mut writer)?;
        Ok(())
    }

    /// Writes the function values, module functions, private homes, and the host payload.
    fn write_functions_and_modules(
        &self,
        mut writer: &mut Writer,
        write_host: impl FnOnce(&dyn Host, &mut crate::SnapshotWriter<'_>) -> Result<(), String>,
    ) -> SnapshotResult<()> {
        self.write_function_values(writer)?;
        self.write_module_functions(writer)?;
        self.write_private_and_wasm_state(writer)?;
        let Self { heap, host, .. } = self;
        write_host(
            &**host,
            &mut crate::SnapshotWriter {
                writer: &mut writer,
                heap,
            },
        )
        .map_err(SnapshotError)?;
        Ok(())
    }

    /// Writes the private names and classes, the WebAssembly intrinsics and the instanceof holder.
    fn write_private_and_wasm_state(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let Self { private, proof, .. } = self;
        private.homes.snap(writer)?;
        // The heap keeps the closures and homes of the classes evaluated so far, so a restored
        // VM must know them: a second evaluation of one shares its private names.
        private.classes.snap(writer)?;
        let wasm_js::WasmJsIntrinsics {
            module,
            instance,
            memory,
            table,
            global,
            tag,
            js_tag,
        } = &self.module.wasm_js;
        [*module, *instance, *memory, *table, *global, *tag, *js_tag].snap(writer)?;
        writer.value(proof.instanceof_has_instance_holder);
        Ok(())
    }

    /// Writes each function-cache key with its live functions, held weakly by the heap.
    fn write_function_values(&self, writer: &mut Writer) -> SnapshotResult<()> {
        writer.len(self.call.function_values.len());
        for (key, handles) in self.call.function_values.iter() {
            key.snap(writer)?;
            let live = handles
                .iter()
                .filter_map(|handle| self.heap.weak_value(*handle))
                .collect::<Vec<_>>();
            writer.values(&live);
        }
        Ok(())
    }

    /// Writes each module instance's hoisted declarations that the heap still holds.
    fn write_module_functions(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let live_module_functions = self
            .module
            .functions
            .iter()
            .filter_map(|(program, id, handle)| Some((program, id, self.heap.weak_value(handle)?)))
            .collect::<Vec<_>>();
        writer.len(live_module_functions.len());
        for (program, id, function) in live_module_functions {
            program.snap(writer)?;
            writer.u32(id);
            writer.value(function);
        }
        Ok(())
    }

    /// What a snapshot cannot be taken across that is running or waiting now, if anything.
    fn running_work(&self) -> Option<&'static str> {
        self.running_execution()
            .or_else(|| self.running_embedding())
    }

    /// The running frames, jobs and lane completions a snapshot cannot be taken across.
    fn running_execution(&self) -> Option<&'static str> {
        let running = [
            (
                "a running frame",
                self.frames.is_empty()
                    && self.native.stack_frames.is_empty()
                    && self.active.call_roots.is_empty(),
            ),
            ("a with statement", self.with_stack.is_empty()),
            (
                "a pending job",
                self.realm.jobs.is_empty()
                    && self.job.kept_alive.is_empty()
                    && !self.native.microtask_running,
            ),
            ("a lane completion", self.lane.completion.is_none()),
            ("a lane native call", self.lane.native.is_none()),
        ];
        running
            .into_iter()
            .find(|(_, quiescent)| !quiescent)
            .map(|(what, _)| what)
    }

    /// The waiters, evals and WebAssembly exports a snapshot cannot be taken across.
    fn running_embedding(&self) -> Option<&'static str> {
        let running = [
            (
                "an Atomics waiter",
                self.job.shared_async_waiters.is_empty() && !self.job.test262_agent.installed,
            ),
            (
                "an eval or construction",
                !self.eval.direct
                    && self.eval.direct_var_program.is_none()
                    && !self.eval.parameter
                    && !self.eval.script_context
                    && !self.module.deferred_dependency_batch
                    && self.call.construct_target.is_none(),
            ),
            (
                "WebAssembly",
                self.module.wasm_exported_functions.is_empty(),
            ),
        ];
        running
            .into_iter()
            .find(|(_, quiescent)| !quiescent)
            .map(|(what, _)| what)
    }
}
