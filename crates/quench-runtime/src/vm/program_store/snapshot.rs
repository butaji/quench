//! The program store's part of a snapshot (`crate::snapshot`): every stored program at its id
//! with the heap values it roots. The main program is left out: a restoring VM installs its
//! own entry there. Lazily derived views (lane views, compiled tiers, root slot rules) are
//! rebuilt on first use, as for a program just inserted.

use super::*;
use crate::snapshot::{
    Reader, Snap, SnapshotError, SnapshotResult, Writer, read_list, snapshot_enum,
};

/// The snapshot tag of an `eval` origin.
const EVAL_ORIGIN_TAG: u8 = 2;
/// The snapshot tag of a `Function` constructor origin.
const FUNCTION_CONSTRUCTOR_ORIGIN_TAG: u8 = 3;

snapshot_enum!(program_scope: ProgramScope { Own, Global, GlobalVariables, Caller, Enclosed });

impl ProgramStore {
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut Writer,
        elements: &crate::heap::ElementArena,
    ) -> SnapshotResult<()> {
        let Self {
            programs,
            global_eval_programs,
            owned_scripts,
            reclaim_passes,
            unchecked_reclaimable,
            // Compiled code is never in a snapshot: its budgets and memos start over.
            ..
        } = self;
        if owned_scripts.iter().any(Option::is_some) {
            return Err(SnapshotError::unsupported(
                "scripts an embedder compiled and holds",
            ));
        }
        writer.len(programs.len());
        for (index, entry) in programs.iter().enumerate() {
            match entry {
                Some(entry) if index != ProgramId::MAIN.index() => {
                    writer.bool(true);
                    entry.write_snapshot(writer, elements)?;
                }
                _ => writer.bool(false),
            }
        }
        writer.len(global_eval_programs.len());
        for (source, program) in global_eval_programs {
            source.text.write_snapshot(writer);
            writer.u32(program.raw());
        }
        writer.u64(*reclaim_passes);
        writer.len(*unchecked_reclaimable);
        Ok(())
    }

    /// The store `write_snapshot` wrote, whose programs keep their records in `bytes` (the
    /// snapshot `reader` reads) and share `atoms`. The main program's slot is left empty.
    pub(crate) fn read_snapshot(
        reader: &mut Reader<'_>,
        bytes: &crate::KeptBytes,
        atoms: &Rc<crate::bytecode::AtomSequence>,
        arena: &mut crate::heap::ElementArena,
    ) -> SnapshotResult<Self> {
        let count = reader.len()?;
        let mut programs = Vec::with_capacity(count);
        for _ in 0..count {
            programs.push(if reader.bool()? {
                Some(Box::new(ProgramEntry::read_snapshot(reader, bytes, atoms, arena)?))
            } else {
                None
            });
        }
        // `JsString` caches its flattened units in a `OnceCell`; `Hash` and `Eq` read only the
        // hash and the units. The hash is derived from the text, so the snapshot keeps the text.
        #[allow(clippy::mutable_key_type)]
        let global_eval_programs = read_list(reader, |reader| {
            let text = JsString::read_snapshot(reader)?;
            Ok((
                crate::vm::eval::eval_source::EvalSource {
                    hash: text.units().text_hash(),
                    text,
                },
                ProgramId::from_raw(reader.u32()?),
            ))
        })?
        .into_iter()
        .collect();
        let mut store = Self::default();
        store.programs = programs;
        store.global_eval_programs = global_eval_programs;
        store.reclaim_passes = reader.u64()?;
        store.unchecked_reclaimable = reader.len()?;
        Ok(store)
    }
}

impl ProgramEntry {
    fn write_snapshot(
        &self,
        writer: &mut Writer,
        elements: &crate::heap::ElementArena,
    ) -> SnapshotResult<()> {
        if self.wasm_signatures.is_some()
            || self.residual.kind == crate::bytecode::ProgramKind::Wasm
        {
            return Err(SnapshotError::unsupported("WebAssembly"));
        }
        self.write_code(writer, elements);
        self.write_bindings(writer)
    }

    /// The residual's source and encoding with the sizes a restored entry needs, then the
    /// constant tables.
    fn write_code(&self, writer: &mut Writer, elements: &crate::heap::ElementArena) {
        let residual = &self.residual;
        writer.bool(residual.source.is_some());
        if let Some(source) = &residual.source {
            source.text.write_snapshot(writer);
        }
        // The sizes a restored entry needs before its residual is decoded.
        writer.len(residual.regexp_literal_sites.len());
        writer.len(residual.functions.len());
        let sites = residual.cache_site_counts();
        writer.u16(sites.fields);
        writer.len(sites.methods);
        writer.len(sites.objects);
        writer.bytes(&residual.encode_snapshot());
        writer.values(&self.constants);
        // Each holder is a heap array, whose run the heap snapshot keeps as an arena section.
        let mut arrays: Vec<_> = self.const_arrays.iter().collect();
        arrays.sort_unstable_by_key(|(key, _)| **key);
        writer.len(arrays.len());
        for ((start, count), holder) in arrays {
            writer.u32(*start);
            writer.u32(*count);
            writer.value(*holder);
        }
        let sources: Vec<(usize, crate::value::Value)> = self
            .function_sources
            .iter()
            .enumerate()
            .filter_map(|(function, source)| Some((function, *source.as_ref()?)))
            .collect();
        writer.len(sources.len());
        for (function, source) in sources {
            writer.len(function);
            writer.value(source);
        }
    }

    /// The module environment and imports, the origin and the reclaim state that follow the code.
    fn write_bindings(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let Self {
            module_environment,
            import_meta,
            module_imports,
            module,
            scope,
            origin,
            script_or_module,
            reclaimable,
            pass,
            ..
        } = self;
        module_environment.snap(writer)?;
        import_meta.snap(writer)?;
        write_module_imports(writer, module_imports);
        writer.bool(*module);
        program_scope::write(writer, *scope);
        write_origin(writer, origin);
        script_or_module.snap(writer)?;
        reclaimable.snap(writer)?;
        writer.u64(*pass);
        Ok(())
    }

    fn read_snapshot(
        reader: &mut Reader<'_>,
        bytes: &crate::KeptBytes,
        atoms: &Rc<crate::bytecode::AtomSequence>,
        arena: &mut crate::heap::ElementArena,
    ) -> SnapshotResult<Self> {
        let (residual, regexp_literal_sites, functions) =
            read_residual_snapshot(reader, bytes, atoms)?;
        let constants = reader.values()?;
        let (const_arrays, function_sources) = read_code_tables(reader, arena, functions)?;
        let module_environment = Snap::unsnap(reader)?;
        let import_meta = Snap::unsnap(reader)?;
        let module_imports = read_module_imports(reader)?;
        let module = reader.bool()?;
        let scope = program_scope::read(reader)?;
        let origin = read_origin(reader)?;
        let script_or_module = Snap::unsnap(reader)?;
        let reclaimable: Option<usize> = Snap::unsnap(reader)?;
        let pass = reader.u64()?;
        Ok(Self::restored(RestoredEntry {
            residual,
            regexp_literal_sites,
            functions,
            constants,
            const_arrays,
            function_sources,
            module_environment,
            import_meta,
            module_imports,
            module,
            scope,
            origin,
            script_or_module,
            reclaimable,
            pass,
        }))
    }

    /// The entry a snapshot restores: its decoded record, with the views it derives on first use
    /// left empty.
    fn restored(entry: RestoredEntry) -> Self {
        let heads = super::loop_heads(&entry.residual);
        let loop_runs = super::unit_run_counts(heads.len());
        Self {
            regexp_literals: vec![None; entry.regexp_literal_sites],
            regexp_receivers: Vec::new(),
            regexp_arguments: Vec::new(),
            views_in_lane: super::LaneViews::default(),
            raw_masks: Default::default(),
            js_entry_facts: super::JsEntryFactsTable::default(),
            unit_runs: super::unit_run_counts(entry.functions),
            loop_heads: heads,
            loop_runs,
            loop_flags: super::zeroed_counts(entry.functions),
            residual: entry.residual,
            wasm_signatures: None,
            constants: entry.constants.into(),
            const_arrays: entry.const_arrays.into_iter().collect(),
            function_sources: entry.function_sources,
            module_environment: entry.module_environment,
            import_meta: entry.import_meta,
            module_imports: entry.module_imports,
            root_slots: std::cell::OnceCell::new(),
            root_bindings: std::cell::OnceCell::new(),
            root_constants: Default::default(),
            module: entry.module,
            compiled: None,
            jit_tiers: JitTierManager::default(),
            scope: entry.scope,
            origin: entry.origin,
            script_or_module: entry.script_or_module,
            reclaimable: entry.reclaimable,
            pass: entry.pass,
            minor_root_traces: PromotionAge::OLDEST.minors(),
        }
    }
}

impl ProgramStore {
    /// Installs `main` in the main program's slot, which a restored store leaves empty.
    pub(crate) fn install_main(&mut self, main: Rc<ResidualProgram>) {
        let restored = std::mem::take(&mut self.programs);
        let module = main.is_module();
        let id = self.insert_shared(main);
        debug_assert_eq!(id, Some(ProgramId::MAIN));
        if module && let Some(entry) = self.entry_mut(ProgramId::MAIN) {
            entry.module = true;
        }
        self.programs.extend(restored.into_iter().skip(1));
    }
}

/// The module's import table: each slot with its value or its binding.
fn write_module_imports(writer: &mut Writer, module_imports: &[(u16, ModuleImport)]) {
    writer.len(module_imports.len());
    for (slot, import) in module_imports {
        writer.u16(*slot);
        match import {
            ModuleImport::Value(value) => {
                writer.u8(0);
                writer.value(*value);
            }
            ModuleImport::Binding(program, slot, environment) => {
                writer.u8(1);
                writer.u32(program.raw());
                writer.u16(*slot);
                writer.value(*environment);
            }
        }
    }
}

/// The compilation origin's tag, then the program or caller it names.
fn write_origin(writer: &mut Writer, origin: &CompilationOrigin) {
    match origin {
        CompilationOrigin::Source => writer.u8(0),
        CompilationOrigin::SharedScript { source } => {
            writer.u8(1);
            writer.u32(source.raw());
        }
        CompilationOrigin::Eval { caller } => {
            writer.u8(EVAL_ORIGIN_TAG);
            writer.bool(caller.is_some());
            if let Some(caller) = caller {
                caller.write_snapshot(writer);
            }
        }
        CompilationOrigin::FunctionConstructor { caller } => {
            writer.u8(FUNCTION_CONSTRUCTOR_ORIGIN_TAG);
            caller.write_snapshot(writer);
        }
    }
}

/// Reads the module's import table written by `write_module_imports`.
fn read_module_imports(reader: &mut Reader<'_>) -> SnapshotResult<Vec<(u16, ModuleImport)>> {
    read_list(reader, |reader| {
        let slot = reader.u16()?;
        let import = match reader.u8()? {
            0 => ModuleImport::Value(reader.value()?),
            1 => ModuleImport::Binding(
                ProgramId::from_raw(reader.u32()?),
                reader.u16()?,
                reader.value()?,
            ),
            _ => return Err(SnapshotError("invalid snapshot module import".into())),
        };
        Ok((slot, import))
    })
}

/// Reads a compilation origin written by `write_origin`.
fn read_origin(reader: &mut Reader<'_>) -> SnapshotResult<CompilationOrigin> {
    Ok(match reader.u8()? {
        0 => CompilationOrigin::Source,
        1 => CompilationOrigin::SharedScript {
            source: ProgramId::from_raw(reader.u32()?),
        },
        EVAL_ORIGIN_TAG => CompilationOrigin::Eval {
            caller: if reader.bool()? {
                Some(JsString::read_snapshot(reader)?)
            } else {
                None
            },
        },
        FUNCTION_CONSTRUCTOR_ORIGIN_TAG => CompilationOrigin::FunctionConstructor {
            caller: JsString::read_snapshot(reader)?,
        },
        _ => return Err(SnapshotError("invalid snapshot program origin".into())),
    })
}

/// A program entry's snapshot record, decoded: what `ProgramEntry::restored` is built from.
struct RestoredEntry {
    residual: Residual,
    regexp_literal_sites: usize,
    functions: usize,
    constants: Vec<Value>,
    const_arrays: Vec<((u32, u32), Value)>,
    function_sources: Vec<Option<Value>>,
    module_environment: Option<Value>,
    import_meta: Option<Value>,
    module_imports: Vec<(u16, ModuleImport)>,
    module: bool,
    scope: ProgramScope,
    origin: CompilationOrigin,
    script_or_module: Option<Rc<str>>,
    reclaimable: Option<usize>,
    pass: u64,
}

/// The residual's source text, sizes and encoding, which decodes on first use. Returns the
/// residual with the two sizes a restored entry needs.
fn read_residual_snapshot(
    reader: &mut Reader<'_>,
    bytes: &crate::KeptBytes,
    atoms: &Rc<crate::bytecode::AtomSequence>,
) -> SnapshotResult<(Residual, usize, usize)> {
    let text = if reader.bool()? {
        Some(crate::bytecode::SourceText::read_snapshot(reader)?)
    } else {
        None
    };
    let regexp_literal_sites = reader.len()?;
    let functions = reader.len()?;
    let sites = crate::bytecode::CacheSiteCounts {
        fields: reader.u16()?,
        methods: reader.len()?,
        objects: reader.len()?,
    };
    let encoded_len = reader.len()?;
    let encoded_start = reader.position();
    reader.skip(encoded_len)?;
    let window = crate::snapshot::Window::new(bytes.clone(), encoded_start, encoded_len)?;
    ResidualProgram::verify_snapshot(window.as_ref())
        .map_err(|error| SnapshotError(format!("snapshot program: {error}")))?;
    let residual = Residual::encoded(
        sites,
        EncodedResidual {
            bytes: Rc::new(window),
            text,
            atoms: atoms.clone(),
        },
    );
    Ok((residual, regexp_literal_sites, functions))
}

/// The constant arrays and the function sources a snapshot records, each sorted by its key on
/// write. A source's function must be one of the `functions` the entry has.
fn read_code_tables(
    reader: &mut Reader<'_>,
    _arena: &mut crate::heap::ElementArena,
    functions: usize,
) -> SnapshotResult<(Vec<((u32, u32), Value)>, Vec<Option<Value>>)> {
    let const_arrays = read_list(reader, |reader| {
        let key = (reader.u32()?, reader.u32()?);
        Ok((key, reader.value()?))
    })?;
    let mut function_sources = Vec::new();
    let sources = read_list(reader, |reader| {
        let function = reader.len()?;
        if function >= functions {
            return Err(SnapshotError("snapshot function source".into()));
        }
        Ok((function, reader.value()?))
    })?;
    for (function, source) in sources {
        *super::grown_slot(&mut function_sources, function) = Some(source);
    }
    Ok((const_arrays, function_sources))
}
