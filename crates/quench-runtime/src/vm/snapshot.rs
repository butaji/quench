//! The VM's part of a startup snapshot (`crate::snapshot`). A snapshot is taken between jobs,
//! with no frame running, and holds every identity space at the indices it had: heap slots and
//! records, atoms, shapes and program ids. A value's bits therefore mean the same thing in the
//! restored VM, which restores each table in place rather than translating values.
//!
//! The main program is the one part left out: it is the entry of the process that took the
//! snapshot. A restoring process installs its own entry there, its atoms renumbered into the
//! restored atom sequence. Caches and memos derived from shapes, programs or values start
//! empty, as after the collection that invalidates them.

use super::*;
use crate::snapshot::{Reader, Snap, SnapshotError, SnapshotResult, Writer, read_list};

/// Every VM field that holds the active realm's or the VM's prototype of a builtin family.
/// One list, so writing and reading cannot disagree about which fields or their order.
macro_rules! builtin_prototypes {
    ($apply:ident) => {
        $apply!(
            object_proto,
            function_proto,
            array_proto,
            string_proto,
            number_proto,
            array_buffer_proto,
            shared_array_buffer_proto,
            array_iterator_proto,
            typed_array_proto,
            data_view_proto,
            map_proto,
            set_proto,
            shadow_realm_proto,
            map_iterator_proto,
            set_iterator_proto,
            weak_map_proto,
            weak_set_proto,
            weak_ref_proto,
            finalization_registry_proto,
            iterator_proto,
            string_iterator_proto,
            regexp_string_iterator_proto,
            generator_proto,
            iterator_helper_proto,
            wrap_for_valid_iterator_proto,
            async_iterator_proto,
            async_generator_proto,
            async_from_sync_iterator_proto,
            regexp_proto,
            temporal_plain_date_proto,
            temporal_plain_time_proto,
            temporal_plain_month_day_proto,
            temporal_plain_year_month_proto
        )
    };
}

mod field_guard;
mod snap_impls;
mod write;

impl Vm {
    /// Makes this VM, newly made, the one `write_snapshot` wrote into `bytes`, with `entry` as
    /// its main program; returns `entry` with its atoms numbered as the restored VM's, which
    /// is the program the restored VM runs. The host's own state is restored apart.
    pub(crate) fn restore_snapshot(
        &mut self,
        bytes: crate::KeptBytes,
        entry: &ResidualProgram,
        read_host: impl FnOnce(&mut dyn Host, &mut crate::SnapshotReader<'_, '_>) -> Result<(), String>,
    ) -> SnapshotResult<ResidualProgram> {
        self.restore_snapshot_state(bytes, None, read_host)?;
        let main = self.rebased_entry(entry)?;
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("snapshot_entry");
        self.install_restored_main(Rc::new(main.clone()));
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("snapshot_ready");
        Ok(main)
    }

    pub fn restore_snapshot_state(
        &mut self,
        bytes: crate::KeptBytes,
        native: Option<&ResidualProgram>,
        read_host: impl FnOnce(&mut dyn Host, &mut crate::SnapshotReader<'_, '_>) -> Result<(), String>,
    ) -> SnapshotResult<()> {
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("snapshot_restore_begin");
        let mut reader = Reader::new(
            (*bytes).as_ref(),
            Some(self.core.host_statics.kept_bytes_read),
        )?;
        self.read_header(&mut reader, native)?;
        quench_alloc::align_dump_phase();
        self.read_atoms(&mut reader, native.map(|program| &program.atoms))?;
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("snapshot_atoms");
        quench_alloc::align_dump_phase();
        self.read_heap(&mut reader)?;
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("snapshot_heap");
        self.read_realm_and_programs(&mut reader, &bytes)?;
        quench_alloc::align_dump_phase();
        self.read_shapes(&mut reader)?;
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("snapshot_shapes");
        self.read_symbols_and_descriptors(&mut reader)?;
        quench_alloc::align_dump_phase();
        self.read_function_values(&mut reader)?;
        self.read_module_functions(&mut reader)?;
        self.read_host_state(&mut reader, read_host)?;
        reader.finish()?;
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("snapshot_host");
        Ok(())
    }

    /// Reads the realm, its runtime tables and then the programs, each after a dump-phase boundary.
    fn read_realm_and_programs(
        &mut self,
        reader: &mut Reader<'_>,
        bytes: &crate::KeptBytes,
    ) -> SnapshotResult<()> {
        quench_alloc::align_dump_phase();
        self.read_realm(reader)?;
        self.read_runtime_tables(reader)?;
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("snapshot_realm");
        quench_alloc::align_dump_phase();
        self.program_state.programs =
            ProgramStore::read_snapshot(reader, bytes, &self.atom_state.atom_sequence)?;
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("snapshot_programs");
        Ok(())
    }

    /// Reads the heap, then the typeof names and learned receivers it leaves to derive again.
    fn read_heap(&mut self, reader: &mut Reader<'_>) -> SnapshotResult<()> {
        self.core.heap = Heap::read_snapshot(reader, self.core.heap.memory_policy())?;
        self.forget_learned_receivers();
        self.intern_typeof_names();
        Ok(())
    }

    /// Reads the header flags, which name the specialization a native program must share.
    fn read_header(
        &mut self,
        reader: &mut Reader<'_>,
        native: Option<&ResidualProgram>,
    ) -> SnapshotResult<()> {
        self.core.specialized = reader.bool()?;
        self.core.main_realm = reader.value()?;
        if native.is_some_and(|program| program.specialized != self.core.specialized) {
            return Err(SnapshotError(
                "native script specialization does not match runtime".into(),
            ));
        }
        Ok(())
    }

    /// Reads the realm's globals, lexical state, intrinsics, builtin prototypes and promise
    /// state, as `write_realm` wrote them.
    fn read_realm(&mut self, reader: &mut Reader<'_>) -> SnapshotResult<()> {
        self.core.realm.globals = reader.value()?;
        self.lanes.realm_native_proofs.forget();
        self.core.realm.global_lexical_declarations = Snap::unsnap(reader)?;
        self.core.realm.global_lexical_bindings = Snap::unsnap(reader)?;
        self.core.realm.immutable_global_lexical_bindings = Snap::unsnap(reader)?;
        self.core.realm.global_lexical_states = Snap::unsnap(reader)?;
        self.core.realm.parked = Snap::unsnap(reader)?;
        self.core.realm.intrinsics = Snap::unsnap(reader)?;
        self.core.realm.template_objects = Snap::unsnap(reader)?;
        // The restored realms' declarations may shadow names a derived view's hints read.
        self.note_global_lexical_names();
        self.core.realm.promise = promise::PromiseRuntime::read_snapshot(reader)?;
        macro_rules! read_prototypes {
            ($($field:ident),*) => { $( self.$field = reader.value()?; )* };
        }
        builtin_prototypes!(read_prototypes);
        for proto in &mut self.prototypes.typed_array_protos {
            *proto = reader.value()?;
        }
        // The promise fields follow the restored active realm from its intrinsics.
        let intrinsics = &self.core.realm.intrinsics;
        self.prototypes.promise_proto = intrinsics
            .builtin_prototypes
            .get(&(self.core.realm.globals, Native::Promise))
            .copied()
            .unwrap_or(Value::NULL);
        self.prototypes.promise_constructor = intrinsics
            .promise_constructors
            .get(&self.core.realm.globals)
            .copied()
            .unwrap_or(Value::NULL);
        Ok(())
    }

    /// Reads the native table, the kept atom strings, the startup intrinsics and the scope flag,
    /// then refreshes the call refusal they decide.
    fn read_runtime_tables(&mut self, reader: &mut Reader<'_>) -> SnapshotResult<()> {
        self.core.natives = Snap::unsnap(reader)?;
        Vec::<(Atom, Value)>::unsnap(reader)?
            .into_iter()
            .for_each(|(atom, string)| self.core.heap.register_string_atom(string, atom, true));
        self.core.startup_intrinsics =
            startup_intrinsics::StartupIntrinsics::read_snapshot(reader)?;
        self.call_stack.with_scope_entered = reader.bool()?;
        self.refresh_call_refusal();
        Ok(())
    }

    /// Reads the symbol registries, the fixed atoms and the descriptors that
    /// `write_shapes_and_symbols` wrote.
    fn read_symbols_and_descriptors(&mut self, reader: &mut Reader<'_>) -> SnapshotResult<()> {
        self.atom_state.symbol_registry = Snap::unsnap(reader)?;
        self.atom_state.well_known_symbols = Snap::unsnap(reader)?;
        self.atom_state.length_atom = reader.u32()?;
        self.atom_state.prototype_atom = reader.u32()?;
        self.atom_state.to_fixed_atom = reader.u32()?;
        self.atom_state.to_precision_atom = reader.u32()?;
        self.atom_state.runtime_atoms = Snap::unsnap(reader)?;
        self.object_tables.descriptors = Snap::unsnap(reader)?;
        Ok(())
    }

    /// Reads the private names, the WebAssembly intrinsics and the host payload, which must end
    /// the snapshot.
    fn read_host_state(
        &mut self,
        reader: &mut Reader<'_>,
        read_host: impl FnOnce(&mut dyn Host, &mut crate::SnapshotReader<'_, '_>) -> Result<(), String>,
    ) -> SnapshotResult<()> {
        self.object_tables.private_homes = Snap::unsnap(reader)?;
        self.shape_proofs.private_classes = Snap::unsnap(reader)?;
        let [module, instance, memory, table, global, tag, js_tag] = <[Value; 7]>::unsnap(reader)?;
        self.object_tables.wasm_js = wasm_js::WasmJsIntrinsics {
            module,
            instance,
            memory,
            table,
            global,
            tag,
            js_tag,
        };
        let holder = reader.value()?;
        self.set_instanceof_has_instance_holder(holder);
        quench_alloc::align_dump_phase();
        read_host(
            &mut *self.core.host,
            &mut crate::SnapshotReader {
                reader: &mut *reader,
                heap: &self.core.heap,
            },
        )
        .map_err(SnapshotError)?;
        Ok(())
    }

    /// Reads the function cache: each key's functions, held weakly as the running VM holds them.
    fn read_function_values(&mut self, reader: &mut Reader<'_>) -> SnapshotResult<()> {
        let function_values = read_list(reader, |reader| {
            Ok((<(ProgramId, u32)>::unsnap(reader)?, reader.values()?))
        })?;
        for (key, functions) in function_values {
            let handles = functions
                .into_iter()
                .map(|function| {
                    self.core.heap.weak_handle(function).ok_or_else(|| {
                        SnapshotError("snapshot function cache names a dead value".into())
                    })
                })
                .collect::<SnapshotResult<Vec<_>>>()?;
            self.object_tables.function_values.record(key, handles);
        }
        Ok(())
    }

    /// Reads the module functions: each module instance's hoisted declarations, held weakly as the
    /// running VM holds them.
    fn read_module_functions(&mut self, reader: &mut Reader<'_>) -> SnapshotResult<()> {
        let functions = read_list(reader, |reader| {
            Ok((<ProgramId>::unsnap(reader)?, reader.u32()?, reader.value()?))
        })?;
        for (program, id, function) in functions {
            let handle = self.core.heap.weak_handle(function).ok_or_else(|| {
                SnapshotError("snapshot module function names a dead value".into())
            })?;
            self.object_tables.module_functions.set(program, id, handle);
        }
        Ok(())
    }

    pub fn install_restored_main(&mut self, main: Rc<ResidualProgram>) {
        self.program_state.programs.install_main(main.clone());
        self.rebuild_program_cache_layouts();
        self.materialize_program_constants(ProgramId::MAIN, &main);
        self.set_active_program(ProgramId::MAIN);
    }

    /// The atom sequence `write_snapshot` wrote: the base table, then each appended name, which
    /// the VM indexes again as it appends them.
    fn read_atoms(
        &mut self,
        reader: &mut Reader<'_>,
        native: Option<&AtomTable>,
    ) -> SnapshotResult<()> {
        let base = reader.len()?;
        self.atom_state.atom_text = read_base_atoms(reader, base, native)?;
        let appended = reader.len()?;
        self.atom_state.atom_sequence = Rc::new(crate::bytecode::AtomSequence::new(
            self.atom_state.atom_text.clone(),
        ));
        // Sized for every atom at once: growing would hash every name again.
        self.atom_state.atoms = hashbrown::HashTable::with_capacity(base + appended);
        self.atom_state.array_index_atoms.clear();
        self.atom_state.name_atom_memo.clear();
        self.shape_proofs.private_site_homes.clear();
        self.atom_state.atom_classes.clear();
        self.atom_state.intrinsic_natives.clear();
        self.atom_state.atom_classes.reserve(base + appended);
        self.atom_state
            .atom_classes
            .resize_with(base, Default::default);
        let atom_text = self.atom_state.atom_text.clone();
        for (id, name) in atom_text.iter().enumerate() {
            self.index_atom(Self::atom_hash_str(name), id as Atom, name);
        }
        for _ in 0..appended {
            let name = JsString::read_snapshot(reader)?;
            let hash = crate::vm::wtf16::table_hash(reader.u32()?);
            self.insert_dynamic_atom(name, hash);
        }
        Ok(())
    }

    /// The shape table `write_snapshot` wrote, record by record as the saved VM held it, and
    /// its transition index's slots.
    fn read_shapes(&mut self, reader: &mut Reader<'_>) -> SnapshotResult<()> {
        let records = reader.records::<{ snap_impls::SHAPE_RECORD }>()?;
        let mut shapes = Vec::with_capacity(records.len().max(SHAPE_TABLE_CAPACITY));
        for (id, record) in records.iter().enumerate() {
            let shape = snap_impls::shape_of_record(record)?;
            // A parent precedes its children, and only the first shape, the root, has none.
            if shape
                .parent()
                .map_or(id != 0, |parent| parent as usize >= id)
            {
                return Err(SnapshotError("snapshot shape follows no parent".into()));
            }
            shapes.push(shape);
        }
        if shapes.is_empty() {
            return Err(SnapshotError("snapshot shape table has no root".into()));
        }
        self.shape_state.shapes = shapes;
        self.shape_state.shape_constructors = Snap::unsnap(reader)?;
        self.shape_state.shape_accessors = Snap::unsnap(reader)?;
        self.shape_state.transitions = shape_transitions::ShapeTransitionIndex::from_slots(
            self.shape_state.shapes.len(),
            reader.u64_iter()?,
        )
        .ok_or_else(|| SnapshotError("snapshot transition index names no shape".into()))?;
        shape_lookup::restore_owned_dictionaries(
            &mut self.shape_state.shapes,
            Snap::unsnap(reader)?,
        )?;
        Ok(())
    }

    /// `entry`, compiled apart, with its atoms numbered as this VM's.
    /// An entry decoded from its cached form (`Runtime::compile_entry`) reads that form again,
    /// with this VM's atoms; any other is encoded compactly for the same. Encoding the entry
    /// was about 1.5% of an npm scenario's instructions (chalk, 2026-10-22).
    pub(crate) fn rebased_entry(
        &mut self,
        entry: &ResidualProgram,
    ) -> SnapshotResult<ResidualProgram> {
        // A table in the program's own ids marks the form `decode_trusted` reads.
        let cached = entry
            .encoded_records
            .as_ref()
            .filter(|records| records.atoms.is_none())
            .and_then(|records| {
                ResidualProgram::decode_trusted_interned(records.bytes.clone(), &mut |name| {
                    self.intern_atom(name)
                })
                .ok()
            });
        let mut main = match cached {
            Some(main) => main,
            None => {
                let (bytes, _) = entry.encode_compact();
                let text = entry.source.as_ref().map_or_else(
                    || crate::bytecode::SourceText::Static(""),
                    |source| source.text.clone(),
                );
                let bytes: crate::KeptBytes = Rc::new(bytes);
                ResidualProgram::decode_compact(bytes, &mut |name| self.intern_atom(name), text)
                    .map_err(|error| SnapshotError(format!("snapshot entry: {error}")))?
            }
        };
        main.atoms = AtomTable::shared(
            self.atom_state.atom_sequence.clone(),
            self.atom_state.atom_sequence.len(),
        );
        if entry.validated.holds() {
            main.validated.establish();
        }
        Ok(main)
    }

    /// Every program's cache layout, in id order, with empty caches.
    fn rebuild_program_cache_layouts(&mut self) {
        self.program_state.program_cache_layouts.clear();
        self.program_state.free_cache_layouts.clear();
        self.field_state.field_caches.clear();
        self.field_state.megamorphic_field_indices.clear();
        self.field_state.field_add_indices.clear();
        self.field_state.inherited_field_indices.clear();
        self.field_state.accessor_field_indices.clear();
        self.field_state.accessor_fields.clear();
        self.field_state.method_caches.clear();
        self.shape_state.object_shapes.clear();
        self.field_state.field_cache_writes = Some(Vec::new());
        for index in 0..self.program_state.programs.len() {
            let id = ProgramId::from_raw(index as u32);
            // A restored program's layout comes from its recorded site counts: decoding it
            // waits for its first use, which primes its loops.
            match self.program_state.programs.cache_site_counts(id) {
                Some(sites) => self.append_cache_layout(id, sites),
                None => self
                    .program_state
                    .program_cache_layouts
                    .push(ProgramCacheLayout {
                        sites: Default::default(),
                        field_base: self.field_state.field_caches.len(),
                        method_base: self.field_state.method_caches.len(),
                        object_base: self.shape_state.object_shapes.len(),
                        shared_uncached_field: None,
                    }),
            }
        }
        self.program_state.programs.bump_context_epoch();
    }
}

/// The base atom table a snapshot restores: a native program's own names, which the snapshot
/// must name exactly, or else the table the snapshot holds.
fn read_base_atoms(
    reader: &mut Reader<'_>,
    base: usize,
    native: Option<&AtomTable>,
) -> SnapshotResult<AtomTable> {
    let Some(atoms) = native else {
        return read_snapshot_atom_text(reader, base);
    };
    let mismatch = || SnapshotError("native script atom IDs do not match runtime namespace".into());
    if atoms.len() != base {
        return Err(mismatch());
    }
    for name in atoms.iter() {
        if reader.str()? != name {
            return Err(mismatch());
        }
    }
    Ok(atoms.clone())
}

/// The `base` atom names a snapshot holds, in id order, as one text with its end offsets.
fn read_snapshot_atom_text(reader: &mut Reader<'_>, base: usize) -> SnapshotResult<AtomTable> {
    let mut text = String::new();
    let mut ends = Vec::with_capacity(base);
    for _ in 0..base {
        text.push_str(reader.str()?);
        ends.push(
            u32::try_from(text.len())
                .map_err(|_| SnapshotError("snapshot atom text exceeds u32".into()))?,
        );
    }
    Ok(AtomTable::new(text, ends))
}
