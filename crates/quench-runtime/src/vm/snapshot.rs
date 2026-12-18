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
            object,
            function,
            array,
            string,
            number,
            array_buffer,
            shared_array_buffer,
            array_iterator,
            typed_array,
            data_view,
            map,
            set,
            shadow_realm,
            map_iterator,
            set_iterator,
            weak_map,
            weak_set,
            weak_ref,
            finalization_registry,
            iterator,
            string_iterator,
            regexp_string_iterator,
            generator,
            iterator_helper,
            wrap_for_valid_iterator,
            async_iterator,
            async_generator,
            async_from_sync_iterator,
            regexp,
            temporal_plain_date,
            temporal_plain_time,
            temporal_plain_month_day,
            temporal_plain_year_month
        )
    };
}

mod field_guard;
mod snap_impls;
mod write;

/// The replacement for the main program omitted from the snapshot. A native
/// entry fixes the atom namespace. A portable entry adopts the restored one.
pub enum SnapshotEntry<'a> {
    Portable(&'a ResidualProgram),
    Native(Rc<ResidualProgram>),
}

impl Vm {
    /// Validate and install the same entry. The heap may retain closures
    /// whose function indices belong to this program.
    pub fn restore_snapshot_state(
        &mut self,
        bytes: crate::KeptBytes,
        entry: SnapshotEntry<'_>,
        read_host: impl FnOnce(&mut dyn Host, &mut Reader<'_>) -> SnapshotResult<()>,
    ) -> SnapshotResult<Rc<ResidualProgram>> {
        let (main, native) = match &entry {
            SnapshotEntry::Portable(program) => (*program, None),
            SnapshotEntry::Native(program) => (program.as_ref(), Some(program.as_ref())),
        };
        let mut reader = Reader::new(
            (*bytes).as_ref(),
            Some(self.execution.host_statics.kept_bytes_read),
        )?;
        self.read_header(&mut reader, native)?;
        quench_alloc::align_dump_phase();
        self.read_atoms(&mut reader, native.map(|program| &program.atoms))?;
        quench_alloc::align_dump_phase();
        self.read_heap(&mut reader, main)?;
        self.read_realm_and_programs(&mut reader, &bytes)?;
        quench_alloc::align_dump_phase();
        self.read_shapes(&mut reader)?;
        self.read_symbols_and_descriptors(&mut reader)?;
        quench_alloc::align_dump_phase();
        self.read_function_values(&mut reader)?;
        self.read_module_functions(&mut reader)?;
        self.read_host_state(reader, read_host)?;
        let program = match entry {
            SnapshotEntry::Portable(program) => Rc::new(self.rebased_entry(program)?),
            SnapshotEntry::Native(program) => program,
        };
        self.install_restored_main(program.clone());
        Ok(program)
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
        quench_alloc::align_dump_phase();
        self.programs = ProgramStore::read_snapshot(reader, bytes, &self.atom.sequence)?;
        Ok(())
    }

    /// Snapshots preserve record indices. Verify the permanent name roots before use.
    fn read_heap(&mut self, reader: &mut Reader<'_>, main: &ResidualProgram) -> SnapshotResult<()> {
        let bounds = crate::heap::SnapshotBounds {
            atoms: self.atom.sequence.len(),
            main_functions: main.function_count(),
        };
        self.heap = Heap::read_snapshot(reader, self.heap.memory_policy(), bounds)?;
        self.forget_heap_slots();
        for (value, name) in self
            .atom
            .typeof_names
            .into_iter()
            .zip(crate::bytecode::TYPEOF_NAMES)
        {
            if !self.heap.is_live(value)
                || !self.heap.string_units(value).is_some_and(|units| {
                    matches!(units, wtf16::Units::Ascii(bytes) if bytes == name.as_bytes())
                })
            {
                return Err(SnapshotError("invalid snapshot typeof name".into()));
            }
        }
        Ok(())
    }

    /// Reads the header flags, which name the specialization a native program must share.
    fn read_header(
        &mut self,
        reader: &mut Reader<'_>,
        native: Option<&ResidualProgram>,
    ) -> SnapshotResult<()> {
        self.specialized = reader.bool()?;
        self.proto.main_realm = reader.value()?;
        if native.is_some_and(|program| program.specialized != self.specialized) {
            return Err(SnapshotError(
                "native script specialization does not match runtime".into(),
            ));
        }
        Ok(())
    }

    /// Reads the realm's globals, lexical state, intrinsics, builtin prototypes and promise
    /// state, as `write_realm` wrote them.
    fn read_realm(&mut self, reader: &mut Reader<'_>) -> SnapshotResult<()> {
        self.realm.globals = reader.value()?;
        self.proof.realm_native.forget();
        let lexical = Snap::unsnap(reader)?;
        let inactive = Snap::unsnap(reader)?;
        let parked = Snap::unsnap(reader)?;
        self.realm.restore_lexical_state(lexical, inactive, parked);
        self.realm.intrinsics = Snap::unsnap(reader)?;
        self.realm.template_objects = Snap::unsnap(reader)?;
        // The restored realms' declarations may shadow names a derived view's hints read.
        self.note_global_lexical_names();
        self.realm.promise = promise::PromiseRuntime::read_snapshot(reader)?;
        macro_rules! read_prototypes {
            ($($field:ident),*) => { $( self.proto.$field = reader.value()?; )* };
        }
        builtin_prototypes!(read_prototypes);
        for proto in &mut self.proto.typed_arrays {
            *proto = reader.value()?;
        }
        // The promise fields follow the restored active realm from its intrinsics.
        let intrinsics = &self.realm.intrinsics;
        self.proto.promise = intrinsics
            .builtin_prototypes
            .get(&(self.realm.globals, Native::Promise))
            .copied()
            .unwrap_or(Value::NULL);
        self.proto.promise_constructor = intrinsics
            .promise_constructors
            .get(&self.realm.globals)
            .copied()
            .unwrap_or(Value::NULL);
        Ok(())
    }

    /// Reads the native table, the kept atom strings, the startup intrinsics and the scope flag,
    /// then refreshes the call refusal they decide.
    fn read_runtime_tables(&mut self, reader: &mut Reader<'_>) -> SnapshotResult<()> {
        self.native.table = Snap::unsnap(reader)?;
        Vec::<(Atom, Value)>::unsnap(reader)?
            .into_iter()
            .for_each(|(atom, string)| self.heap.register_string_atom(string, atom, true));
        self.startup_intrinsics = startup_intrinsics::StartupIntrinsics::read_snapshot(reader)?;
        self.scope.with_entered = reader.bool()?;
        self.refresh_call_refusal();
        Ok(())
    }

    /// Reads the symbol registries, the fixed atoms and the descriptors that
    /// `write_shapes_and_symbols` wrote.
    fn read_symbols_and_descriptors(&mut self, reader: &mut Reader<'_>) -> SnapshotResult<()> {
        self.atom.symbol_registry = Snap::unsnap(reader)?;
        self.well_known_symbols = Snap::unsnap(reader)?;
        self.atom.length = Atom::unsnap(reader)?;
        self.atom.prototype = Atom::unsnap(reader)?;
        self.atom.to_fixed = Atom::unsnap(reader)?;
        self.atom.to_precision = Atom::unsnap(reader)?;
        self.atom.runtime = Snap::unsnap(reader)?;
        self.descriptors = Snap::unsnap(reader)?;
        Ok(())
    }

    /// Reads the private names, the WebAssembly intrinsics and the host payload, which must end
    /// the snapshot.
    fn read_host_state(
        &mut self,
        mut reader: Reader<'_>,
        read_host: impl FnOnce(&mut dyn Host, &mut Reader<'_>) -> SnapshotResult<()>,
    ) -> SnapshotResult<()> {
        self.private.homes = Snap::unsnap(&mut reader)?;
        self.private.classes = Snap::unsnap(&mut reader)?;
        let [module, instance, memory, table, global, tag, js_tag] =
            <[Value; 7]>::unsnap(&mut reader)?;
        self.module.wasm_js = wasm_js::WasmJsIntrinsics {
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
        let mut reader = reader.with_heap(&self.heap);
        read_host(&mut *self.host, &mut reader)?;
        reader.finish()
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
                    self.heap.weak_handle(function).ok_or_else(|| {
                        SnapshotError("snapshot function cache names a dead value".into())
                    })
                })
                .collect::<SnapshotResult<Vec<_>>>()?;
            self.call.function_values.record(key, handles);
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
            let handle = self.heap.weak_handle(function).ok_or_else(|| {
                SnapshotError("snapshot module function names a dead value".into())
            })?;
            self.module.functions.set(program, id, handle);
        }
        Ok(())
    }

    fn install_restored_main(&mut self, main: Rc<ResidualProgram>) {
        self.programs.install_main(main.clone());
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
        let names = read_base_atoms(reader, base, native)?;
        let appended = reader.len()?;
        self.reset_atom_index(&names, appended);
        self.private.site_homes.clear();
        for _ in 0..appended {
            let name = JsString::read_snapshot(reader)?;
            let hash = reader.u32()?;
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
                .map_or(id != 0, |parent| parent.index() >= id)
            {
                return Err(SnapshotError("snapshot shape follows no parent".into()));
            }
            let child = shape.last_child.get();
            if child != NO_LAST_CHILD && !(id + 1..records.len()).contains(&(child as usize)) {
                return Err(SnapshotError("snapshot shape names no child".into()));
            }
            shapes.push(shape);
        }
        if shapes.is_empty() {
            return Err(SnapshotError("snapshot shape table has no root".into()));
        }
        self.shapes = shapes;
        self.shape.constructors = Snap::unsnap(reader)?;
        self.shape.accessors = Snap::unsnap(reader)?;
        self.shape.transitions = shape_transitions::ShapeTransitionIndex::from_slots(
            &self.shapes,
            reader.u64_iter()?,
        )
        .ok_or_else(|| SnapshotError("snapshot transition index names no shape".into()))?;
        shape_lookup::restore_owned_dictionaries(&mut self.shapes, Snap::unsnap(reader)?)?;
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
                    self.intern_atom(name).raw()
                })
                .ok()
            });
        let mut main = match cached {
            Some(main) => main,
            None => self.compact_entry(entry)?,
        };
        main.atoms = AtomTable::shared(self.atom.sequence.clone(), self.atom.sequence.len());
        if entry.validated.holds() {
            main.validated.establish();
        }
        Ok(main)
    }

    /// `entry` encoded compactly and decoded again with this VM's atoms, its source text kept.
    fn compact_entry(&mut self, entry: &ResidualProgram) -> SnapshotResult<ResidualProgram> {
        let (bytes, _) = entry.encode_compact();
        let text = entry.source.as_ref().map_or_else(
            || crate::bytecode::SourceText::Static(""),
            |source| source.text.clone(),
        );
        let bytes: crate::KeptBytes = Rc::new(bytes);
        ResidualProgram::decode_compact(bytes, &mut |name| self.intern_atom(name).raw(), text)
            .map_err(|error| SnapshotError(format!("snapshot entry: {error}")))
    }

    /// Every program's cache layout, in id order, with empty caches.
    fn rebuild_program_cache_layouts(&mut self) {
        self.program.cache_layouts.clear();
        self.program.free_cache_layouts.clear();
        self.field.clear_all();
        self.field.holder_hints.probes.clear();
        self.field.clear_fact_entries();
        self.method.caches.borrow_mut().clear();
        self.shape.object.clear();
        self.field.cache_writes = Some(Vec::new());
        for index in 0..self.programs.len() {
            let id = ProgramId::from_raw(index as u32);
            // A restored program's layout comes from its recorded site counts: decoding it
            // waits for its first use, which primes its loops.
            match self.programs.cache_site_counts(id) {
                Some(sites) => self.append_cache_layout(id, sites),
                None => self.program.cache_layouts.push(ProgramCacheLayout {
                    sites: Default::default(),
                    field_base: self.field.caches.len(),
                    method_base: self.method.caches.borrow().len(),
                    object_base: self.shape.object.len(),
                    shared_uncached_field: None,
                }),
            }
        }
        self.programs.bump_context_epoch();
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
        return Ok(AtomTable::above_static(read_snapshot_atom_text(reader, base)?));
    };
    let mismatch = || SnapshotError("native script atom IDs do not match runtime namespace".into());
    if atoms.len() != static_atoms::COUNT + base {
        return Err(mismatch());
    }
    for name in atoms.iter().skip(static_atoms::COUNT) {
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
