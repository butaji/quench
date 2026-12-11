use super::{DependencyGraph, ModuleAssetState, ModuleAssets, PreparedModuleSource};
use crate::NodeHost;
use quench_layers::engine::{emit_native_module_for, lower_native_js_module_for};
use quench_runtime::native_link::{CATALOG_FILENAME, NativeImageInputs, REQUIRED_EXPORTS_FILENAME};
use quench_runtime::{
    Engine, NativeJsCompiler, NativeSourceCompilation, NativeSourceKey, NativeTarget,
    ResidualProgram, Runtime,
};
use std::{
    cell::RefCell,
    collections::BTreeSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
};

mod source_pool;
use source_pool::SourcePool;
mod catalog;
use catalog::*;

pub(super) const NATIVE_ENTRY_NAME: &str = "<quench:aot-entry>";
pub(super) const NATIVE_ENTRY_UNIT: &str = "entry";

/// The host an image executes on: the Node host (`quench`) or the runtime's own `SystemHost`.
/// The catalog and driver are the only places the choice appears; the compiled program, the
/// image objects and the link pipeline are one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ImageHost {
    Node,
    Core,
}

impl ImageHost {
    pub const fn of(core: bool) -> Self {
        if core { Self::Core } else { Self::Node }
    }

    pub const fn crate_path(self) -> &'static str {
        match self {
            Self::Node => "quench",
            Self::Core => "quench_runtime",
        }
    }

    pub const fn host_type(self) -> &'static str {
        match self {
            Self::Node => "quench::NodeHost",
            Self::Core => "quench_runtime::SystemHost",
        }
    }

    /// Whether the catalog binds the program's module assets (only the Node loader reads them).
    pub const fn carries_modules(self) -> bool {
        matches!(self, Self::Node)
    }

    /// Whether the host library exports the lane helpers (the Node host does, from `aot::lane_helper_symbols`).
    pub const fn exports_lane_helpers(self) -> bool {
        matches!(self, Self::Core)
    }
}

/// Original source keys, sorted and deduplicated by full equality. This manifest
/// is compiler input, rather than a list of sources inferred from benchmark names.
#[derive(Default)]
pub struct SourceManifest {
    units: BTreeSet<NativeSourceKey>,
    pub(super) assets: ModuleAssets,
}

pub struct CompiledSource {
    pub key: NativeSourceKey,
    pub program: ResidualProgram,
}

pub struct DeferredSourceSyntaxError {
    pub key: NativeSourceKey,
    pub message: String,
}

pub struct CompiledSources {
    pub entry: ResidualProgram,
    pub units: Vec<CompiledSource>,
    pub syntax_errors: Vec<DeferredSourceSyntaxError>,
    pub assets: ModuleAssets,
}

/// Link inputs written to a fresh compiler-owned directory. Rust macros derive
/// the loader from the same source keys that selected the native compilation.
impl CompiledSources {
    /// The intrinsic families the programs reach (a core image's realm table).
    pub fn builtin_families(&self) -> quench_runtime::BuiltinFamilies {
        super::builtin_families::of(
            std::iter::once(&self.entry).chain(self.units.iter().map(|unit| &unit.program)),
        )
    }

    pub fn emit(
        self,
        directory: &Path,
        target: &NativeTarget,
        host: ImageHost,
    ) -> Result<NativeImageInputs, String> {
        let families = if host == ImageHost::Core {
            self.builtin_families()
        } else {
            quench_runtime::BuiltinFamilies::ALL
        };
        let directory = create_directory(directory)?;
        let pool = SourcePool::new(pool_texts(&self));
        let pool_path = directory.join("source_pool.utf8");
        fs::write(&pool_path, pool.text()).map_err(|error| error.to_string())?;
        let namespace = quench_runtime::NativeProgramNamespace::from_entry(&self.entry)?;
        let mut writer = ProgramWriter {
            target,
            required_exports: BTreeSet::new(),
            objects: Vec::new(),
        };
        let (entry, entry_symbol) =
            writer.write(&directory, &self.entry, NATIVE_ENTRY_UNIT, None)?;
        let mut catalog = fs::File::create(directory.join(CATALOG_FILENAME))
            .map_err(|error| error.to_string())?;
        write_pool_header(&mut catalog, host, &pool_path, families)?;
        write_entry_head(&mut catalog, host, &entry_symbol, &entry)?;
        let units = (&namespace, directory.as_path());
        write_unit_tables(&mut catalog, &pool, &self.units, units, &mut writer)?;
        write_error_table(&mut catalog, &pool, &self.syntax_errors)?;
        if host.carries_modules() {
            write_module_assets(&mut catalog, &directory, &self.assets, &pool)?;
        }
        write_exports(&mut catalog, &directory, host, &writer.required_exports)?;
        Ok(NativeImageInputs::new(
            directory,
            writer.objects,
            host_exports(host),
        ))
    }
}

/// The catalog's export lines: the names the image requires from its program objects, then the
/// host's native JS operations under those names.
fn write_exports(
    catalog: &mut fs::File,
    directory: &Path,
    host: ImageHost,
    required_exports: &BTreeSet<String>,
) -> Result<(), String> {
    write_required_exports(directory, required_exports)?;
    writeln!(
        catalog,
        "quench_runtime::export_native_js_operations!({}, semantic_exports, [{}]);",
        host.host_type(),
        native_exports(required_exports, host).join(",")
    )
    .map_err(|error| error.to_string())
}

/// Creates the fresh compiler-owned `directory` and returns its canonical path.
fn create_directory(directory: &Path) -> Result<PathBuf, String> {
    fs::create_dir(directory).map_err(|error| error.to_string())?;
    directory.canonicalize().map_err(|error| error.to_string())
}

/// Writes the object files of an image's programs into its directory, collecting the exports
/// the image must link.
struct ProgramWriter<'a> {
    target: &'a NativeTarget,
    required_exports: BTreeSet<String>,
    objects: Vec<PathBuf>,
}

impl ProgramWriter<'_> {
    fn write(
        &mut self,
        directory: &Path,
        program: &ResidualProgram,
        name: &str,
        namespace: Option<&quench_runtime::NativeProgramNamespace>,
    ) -> Result<(PathBuf, String), String> {
        write_program(
            program,
            name,
            namespace,
            self.target,
            directory,
            &mut self.required_exports,
            &mut self.objects,
        )
    }
}

/// The catalog's unit table: one object per compiled unit, with its source and key parts.
fn write_unit_tables(
    catalog: &mut fs::File,
    pool: &SourcePool,
    units: &[CompiledSource],
    (namespace, directory): (&quench_runtime::NativeProgramNamespace, &Path),
    writer: &mut ProgramWriter<'_>,
) -> Result<(), String> {
    for (index, unit) in units.iter().enumerate() {
        let (metadata, symbol) = writer.write(
            directory,
            &unit.program,
            &format!("unit_{index}"),
            Some(namespace),
        )?;
        let parts = part_references(pool, unit.key.parts());
        let source = unit.program.source_text().map_or_else(
            || "None".to_owned(),
            |text| format!("Some({})", pool.reference(text)),
        );
        writeln!(
            catalog,
            "source_{index}_table => ({symbol:?}, {:?}, {:?}, [{parts}], source {source}),",
            metadata.to_str().ok_or("native image path is not UTF-8")?,
            unit.key.name()
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// The catalog's syntax error table, closing the catalog's program tables.
fn write_error_table(
    catalog: &mut fs::File,
    pool: &SourcePool,
    errors: &[DeferredSourceSyntaxError],
) -> Result<(), String> {
    writeln!(catalog, "}} errors {{").map_err(|error| error.to_string())?;
    for error in errors {
        let parts = part_references(pool, error.key.parts());
        writeln!(
            catalog,
            "({:?}, [{parts}]) => {},",
            error.key.name(),
            pool.reference(&error.message)
        )
        .map_err(|error| error.to_string())?;
    }
    writeln!(catalog, "}}\n}}").map_err(|error| error.to_string())
}

/// The realm's intrinsic table: a family the program reaches names its installer, and one
/// it does not keeps its realm objects and its installer out of the image.
fn write_builtin_table(
    catalog: &mut fs::File,
    families: quench_runtime::BuiltinFamilies,
) -> Result<(), String> {
    use quench_runtime::BuiltinFamilies as F;
    let installer = |family: F, name: &str| {
        if families.contains(family) {
            format!("Some(quench_runtime::vm::builtin_table::installers::{name})")
        } else {
            "None".to_owned()
        }
    };
    writeln!(catalog, "static BUILTINS: quench_runtime::BuiltinTable = quench_runtime::BuiltinTable {{ families: quench_runtime::BuiltinFamilies::from_bits({}), regexp: {}, typed_memory: {}, collections: {}, date: {}, json: {}, promise: {}, shadow_realm: {} }};",
        families.bits(),
        installer(F::REGEXP, "REGEXP"), installer(F::TYPED_MEMORY, "TYPED_MEMORY"), installer(F::COLLECTIONS, "COLLECTIONS"),
        installer(F::DATE, "DATE"), installer(F::JSON, "JSON"),
        installer(F::PROMISE_ASYNC, "PROMISE_ASYNC"), installer(F::SHADOW_REALM, "SHADOW_REALM"))
        .map_err(|error| error.to_string())
}

/// Write the Node loader's module assets into the catalog: the entry, files, resolutions,
/// views and linked module sources. A core image has no loader, so it writes none.
mod module_assets;
mod units;
use module_assets::{
    write_file_assets, write_imports, write_modules, write_resolutions, write_views,
};
use units::*;

fn write_module_assets(
    catalog: &mut fs::File,
    directory: &Path,
    assets: &ModuleAssets,
    pool: &SourcePool,
) -> Result<(), String> {
    let entry_path = assets
        .entry
        .as_deref()
        .map(|path| path.to_str().ok_or("module entry is not UTF-8"))
        .transpose()?;
    writeln!(
        catalog,
        "quench::linked_module_assets! {{ values embedded_modules; entry {entry_path:?}; files {{"
    )
    .map_err(|error| error.to_string())?;
    write_file_assets(catalog, directory, assets, pool)?;
    writeln!(catalog, "}} resolutions {{").map_err(|error| error.to_string())?;
    write_resolutions(catalog, assets)?;
    writeln!(catalog, "}} views {{").map_err(|error| error.to_string())?;
    write_views(catalog, assets, pool)?;
    writeln!(catalog, "}} imports {{").map_err(|error| error.to_string())?;
    write_imports(catalog, assets)?;
    writeln!(catalog, "}} modules {{").map_err(|error| error.to_string())?;
    write_modules(catalog, assets, pool)?;
    writeln!(catalog, "}} }}").map_err(|error| error.to_string())
}

impl SourceManifest {
    pub fn insert(&mut self, name: &str, parts: &[&str]) -> Result<bool, String> {
        Ok(self.units.insert(NativeSourceKey::new(name, parts)?))
    }

    pub(in crate::aot) fn insert_key(&mut self, key: NativeSourceKey) {
        self.units.insert(key);
    }

    pub fn add_module_graph(&mut self, entry: &Path) -> Result<DependencyGraph, String> {
        let graph = super::graph::discover(self, entry)?;
        self.assets.entry = Some(entry.canonicalize().map_err(|error| error.to_string())?);
        Ok(graph)
    }

    pub fn units(&self) -> impl ExactSizeIterator<Item = &NativeSourceKey> {
        self.units.iter()
    }
    pub fn assets(&self) -> &ModuleAssets {
        &self.assets
    }

    /// Stage only Node's existing pre-entry bootstrap lifecycle. The snapshot
    /// boundary forbids process-state capture and stops before user preloads,
    /// entry loading, IPC activation and event-loop execution.
    pub fn capture_bootstrap() -> Result<Self, String> {
        Self::capture(
            crate::host::startup_snapshot::SnapshotKind::Bootstrap,
            Vec::new(),
        )
    }

    /// The existing Node snapshot preload set, staged before any application.
    pub fn capture_preloaded() -> Result<Self, String> {
        Self::capture(
            crate::host::startup_snapshot::SnapshotKind::Preloaded,
            Vec::new(),
        )
    }

    /// Node SDK policies are Rust; only startup inputs can contribute guest source.
    /// Keep this entry point for callers combining bootstrap and application manifests.
    /// The bootstrap with the builtins the graph names loaded, as the image's snapshot
    /// keeps them (`DependencyGraph::snapshot_builtins`).
    pub fn capture_for_graph(graph: &DependencyGraph) -> Result<Self, String> {
        Self::capture(
            crate::host::startup_snapshot::SnapshotKind::Bootstrap,
            graph.snapshot_builtins(),
        )
    }

    pub fn extend(&mut self, other: Self) -> Result<(), String> {
        self.assets.extend(other.assets)?;
        self.units.extend(other.units);
        Ok(())
    }

    fn capture(
        stage: crate::host::startup_snapshot::SnapshotKind,
        builtins: Vec<String>,
    ) -> Result<Self, String> {
        let inputs = Rc::new(RefCell::new(Self::default()));
        let captured = inputs.clone();
        let mut host = NodeHost::new(vec!["quench".into()])
            .with_exec_argv(Vec::new())?
            .with_native_programs(move |name, parts| {
                captured.borrow_mut().insert(name, parts)?;
                Ok(None)
            });
        host.building_snapshot = Some(stage);
        host.snapshot_builtins = builtins;
        let assets = Rc::new(RefCell::new(ModuleAssets::default()));
        host.module_assets = ModuleAssetState::Capture(assets.clone());
        let mut runtime = Runtime::new(host);
        let entry =
            Engine::specialize("", NATIVE_ENTRY_NAME).map_err(|errors| format!("{errors:?}"))?;
        runtime
            .execute_deferred_jobs(&entry)
            .map_err(|error| match error.source_location() {
                Some((file, line, column, _)) => format!("{file}:{line}:{column}: {error}"),
                None => error.to_string(),
            })?;
        drop(runtime);
        let mut manifest = Rc::try_unwrap(inputs)
            .map_err(|_| "bootstrap source collector is still borrowed".to_owned())?
            .into_inner();
        manifest.assets = Rc::try_unwrap(assets)
            .map_err(|_| "module asset collector is still borrowed".to_owned())?
            .into_inner();
        Ok(manifest)
    }

    /// Compile a closed program whose whole source is the entry (`Variant::Core`): the entry
    /// program is the application itself, not the Node loader's empty bootstrap hook.
    pub fn compile_closed(
        self,
        source: &str,
        kind: quench_runtime::SourceKind,
    ) -> Result<CompiledSources, String> {
        let mut compiler = NativeJsCompiler::new(true);
        let entry = match kind {
            quench_runtime::SourceKind::Module => {
                compiler.compile_module(source, NATIVE_ENTRY_NAME)
            }
            quench_runtime::SourceKind::Script | quench_runtime::SourceKind::Eval => compiler
                .compile_script(
                    source,
                    NATIVE_ENTRY_NAME,
                    quench_runtime::HostScriptOptions {
                        keep_records: true,
                        ..Default::default()
                    },
                ),
        }
        .map_err(|errors| format!("{errors:?}"))?;
        Ok(CompiledSources {
            entry: compiler.finish(entry)?,
            units: Vec::new(),
            syntax_errors: Vec::new(),
            assets: self.assets,
        })
    }

    /// Compile every recorded body before execution; no application is trained
    /// or executed to create these native compilation records.
    pub fn compile(self) -> Result<CompiledSources, String> {
        let mut compiler = NativeJsCompiler::new(true);
        let entry = match self
            .assets
            .entry
            .as_ref()
            .and_then(|path| self.assets.files.get(path).map(|file| (path, file.kind)))
        {
            Some((path, quench_runtime::SourceKind::Module)) => {
                let url =
                    url::Url::from_file_path(path).map_err(|_| "invalid ES module entry path")?;
                let source = format!(
                    "import {};",
                    serde_json::to_string(url.as_str()).map_err(|error| error.to_string())?
                );
                compiler.compile_module(&source, NATIVE_ENTRY_NAME)
            }
            _ => compiler.compile_script("", NATIVE_ENTRY_NAME, Default::default()),
        }
        .map_err(|errors| format!("{errors:?}"))?;
        let (units, syntax_errors) = compile_units(&mut compiler, self.units)?;
        Ok(CompiledSources {
            entry: compiler.finish(entry)?,
            units,
            syntax_errors,
            assets: self.assets,
        })
    }
}

#[cfg(test)]
mod tests;
