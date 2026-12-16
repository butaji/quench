//! Module discovery: the walk from the entry through the files and modules a program reaches. Each
//! source is parsed once; its requests are recorded in the graph, and the files and modules it
//! loads are queued.

use super::super::ModuleAssets;
use super::builtins::record_builtin;
use super::*;
use crate::host::shared_vm::typescript_files::TypeScriptFile;
use quench_runtime::{Host, ModuleSource, SourceKind};
use std::{cell::RefCell, rc::Rc};

/// A source the walk reads: its module name, its text and how the text parses.
type Source = (String, String, oxc_span::SourceType);

/// The walk's state: what is pending and what was read, the host that resolves modules, and the
/// graph built so far.
struct Discovery<'m> {
    manifest: &'m mut SourceManifest,
    entry: PathBuf,
    host: crate::NodeHost,
    assets: Rc<RefCell<ModuleAssets>>,
    pending_files: BTreeSet<PathBuf>,
    seen_files: BTreeSet<PathBuf>,
    pending_modules: BTreeMap<String, ModuleSource>,
    seen_modules: BTreeSet<String>,
    graph: DependencyGraph,
}

/// Walks the program from `entry`: every file and module it reaches is parsed once, its requests
/// are recorded in the returned graph, and its source obligations in `manifest`.
pub(in crate::aot) fn discover(
    manifest: &mut SourceManifest,
    entry: &Path,
) -> Result<DependencyGraph, String> {
    let entry = entry.canonicalize().map_err(|error| error.to_string())?;
    let assets = Rc::new(RefCell::new(ModuleAssets::default()));
    let mut host = crate::NodeHost::new(vec!["quench".into()]).with_exec_argv(Vec::new())?;
    host.capture_modules(assets.clone());
    let mut walk = Discovery {
        manifest,
        pending_files: BTreeSet::from([entry.clone()]),
        entry,
        host,
        assets,
        seen_files: BTreeSet::new(),
        pending_modules: BTreeMap::new(),
        seen_modules: BTreeSet::new(),
        graph: DependencyGraph::default(),
    };
    while !walk.pending_files.is_empty() || !walk.pending_modules.is_empty() {
        if let Some((name, text, source_type)) = walk.next_source()? {
            walk.visit_source(name, text, source_type)?;
        }
    }
    walk.finish()
}

impl Discovery<'_> {
    /// The next source to parse: a pending file, else a pending module. `None` where the source
    /// needs no parse (a file or module already read, or a file that is not parsed).
    fn next_source(&mut self) -> Result<Option<Source>, String> {
        match self.pending_files.pop_first() {
            Some(path) => self.file_source(path),
            None => {
                let (name, module) = self
                    .pending_modules
                    .pop_first()
                    .expect("pending graph node");
                self.module_source(name, module)
            }
        }
    }

    /// The source of a pending file. Data, native addon and Wasm files end the walk here, and a
    /// module file queues the module it names.
    fn file_source(&mut self, path: PathBuf) -> Result<Option<Source>, String> {
        if !self.seen_files.insert(path.clone()) {
            return Ok(None);
        }
        let bytes = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let extension = path.extension().and_then(|name| name.to_str());
        let kind = commonjs::source_kind_of_real_bytes(&path, &bytes)?;
        self.host
            .record_module_bytes(&path, kind, &bytes)
            .map_err(|error| error.to_string())?;
        if self.leaf_file(&path, extension) {
            return Ok(None);
        }
        if kind == SourceKind::Module {
            self.queue_module_file(&path)?;
            return Ok(None);
        }
        self.commonjs_file(&path, &bytes, extension).map(Some)
    }

    /// Records a file the walk ends at: JSON is data, a Lua chunk names no module, a native addon
    /// and a Wasm module are requirements. Answers whether the file was one of them.
    fn leaf_file(&mut self, path: &Path, extension: Option<&str>) -> bool {
        match extension {
            Some("json" | quench_lua::SOURCE_EXTENSION) => true,
            Some("node") => {
                self.graph.requirements.push(GraphRequirement::NativeAddon {
                    path: path.to_path_buf(),
                });
                true
            }
            Some("wasm") if path == self.entry.as_path() => true,
            Some("wasm") => {
                self.graph.requirements.push(GraphRequirement::Wasm {
                    path: path.to_path_buf(),
                });
                true
            }
            _ => false,
        }
    }

    /// Queues the module a module file names, once the host resolves its URL.
    fn queue_module_file(&mut self, path: &Path) -> Result<(), String> {
        let url = url::Url::from_file_path(path).map_err(|_| "invalid module file URL")?;
        let referrer = if path == self.entry.as_path() {
            super::super::compiler::NATIVE_ENTRY_NAME
        } else {
            path.to_str().ok_or("module path is not UTF-8")?
        };
        let module = self
            .host
            .resolve_dynamic_import(referrer, url.as_str())
            .map_err(|error| error.message)?
            .ok_or("module entry was not resolved")?;
        self.pending_modules.insert(module.name.clone(), module);
        Ok(())
    }

    /// The source of a CommonJS or script file: its text, after recording its prepared form and
    /// its native source obligation.
    fn commonjs_file(
        &mut self,
        path: &Path,
        bytes: &[u8],
        extension: Option<&str>,
    ) -> Result<Source, String> {
        if extension
            .and_then(TypeScriptFile::of_extension)
            .is_some_and(TypeScriptFile::loads_as_commonjs)
        {
            let text = commonjs::source_text(bytes);
            self.host.record_prepared_module(path, &text)?;
        }
        self.manifest
            .insert_key(commonjs::native_commonjs_source(path, bytes)?);
        let typescript = extension.and_then(TypeScriptFile::of_extension).is_some();
        Ok((
            path.to_string_lossy().into_owned(),
            commonjs::source_text(bytes).into_owned(),
            oxc_span::SourceType::script().with_typescript(typescript),
        ))
    }

    /// The source of a pending module: its name's source obligation, unless it is JSON.
    fn module_source(
        &mut self,
        name: String,
        module: ModuleSource,
    ) -> Result<Option<Source>, String> {
        if !self.seen_modules.insert(name.clone()) {
            return Ok(None);
        }
        let path = crate::host::shared_vm::referrer_location(&name)
            .map_err(|error| error.message)?
            .1;
        if path
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            return Ok(None);
        }
        self.manifest.insert(
            &name,
            &["specialized", module.compilation_goal(), &module.source],
        )?;
        Ok(Some((
            name,
            module.source.to_string(),
            oxc_span::SourceType::mjs().with_typescript(module.typescript),
        )))
    }

    /// Parses one source and records what it requires. A source that does not parse is an error.
    fn visit_source(
        &mut self,
        name: String,
        text: String,
        source_type: oxc_span::SourceType,
    ) -> Result<(), String> {
        let body = commonjs::script_body(&text);
        let base = u32::try_from(text.len() - body.len())
            .map_err(|_| "module source exceeds compiler positions")?;
        let allocator = oxc_allocator::Allocator::default();
        let mut parsed = oxc_parser::Parser::new(&allocator, body, source_type)
            .with_options(oxc_parser::ParseOptions {
                allow_return_outside_function: source_type.is_script(),
                ..Default::default()
            })
            .parse();
        if !parsed.diagnostics.is_empty() {
            return Err(format!("{name}: {:?}", parsed.diagnostics));
        }
        quench_runtime::Engine::admit_typescript(&allocator, &mut parsed.program);
        let semantic = oxc_semantic::SemanticBuilder::new().build(&parsed.program);
        self.record_module(
            &name,
            base,
            source_type,
            &parsed.program,
            semantic.semantic.scoping(),
        )?;
        self.queue_asset_files();
        Ok(())
    }

    /// Records one parsed module: its source obligations, its requests, and the files and modules
    /// they load.
    fn record_module(
        &mut self,
        name: &str,
        base: u32,
        source_type: oxc_span::SourceType,
        program: &oxc_ast::ast::Program<'_>,
        scoping: &oxc_semantic::Scoping,
    ) -> Result<(), String> {
        let demands = quench_runtime::Engine::source_demands(program, scoping, true);
        let path = crate::host::shared_vm::referrer_location(name)
            .map_err(|error| error.message)?
            .1;
        self.graph
            .record_source_demands(self.manifest, demands, &path, base);
        let loaders = LoaderBindings::discover(program, scoping, &path);
        let mut requests = Requests::new(scoping, &loaders);
        requests.visit_program(program);
        self.record_global_facts(&mut requests, source_type);
        self.record_dynamic_sites(name, base, &mut requests);
        let module_requests = quench_runtime::Engine::module_requests(program);
        let imports: BTreeSet<String> = module_requests
            .iter()
            .map(|request| request.source.clone())
            .chain(std::mem::take(&mut requests.literal_imports))
            .collect();
        self.graph.module_requests.insert(path.clone(), module_requests);
        self.record_specifiers(name, &path, std::mem::take(&mut requests.specifiers))?;
        self.record_imports(name, imports);
        Ok(())
    }

    /// Records each request specifier of the module `name` at `path`, in the order it made them.
    fn record_specifiers(
        &mut self,
        name: &str,
        path: &Path,
        specifiers: impl IntoIterator<Item = (String, RequestKind)>,
    ) -> Result<(), String> {
        for (specifier, kind) in specifiers {
            record_specifier(
                &mut self.graph,
                &mut self.host,
                &mut self.pending_files,
                name,
                path,
                specifier,
                kind,
            )?;
        }
        Ok(())
    }

    /// Merges the globals, bindings and intl and `this` facts a module's requests found.
    fn record_global_facts(
        &mut self,
        requests: &mut Requests<'_>,
        source_type: oxc_span::SourceType,
    ) {
        self.graph
            .host_globals
            .extend(std::mem::take(&mut requests.host_globals));
        self.graph
            .host_only_globals
            .extend(std::mem::take(&mut requests.host_only_globals));
        self.graph.requires_intl |= requests.intl;
        self.graph
            .global_names
            .extend(std::mem::take(&mut requests.global_names));
        self.graph.script_reads_this |= source_type.is_script() && requests.reads_this;
        self.graph
            .bindings
            .extend(std::mem::take(&mut requests.bindings));
        self.graph.dynamic_bindings |= requests.dynamic_bindings;
    }

    /// Records the `require` and `import` sites a module makes that only run time can load, and
    /// whether the graph imports at run time at all.
    fn record_dynamic_sites(&mut self, name: &str, base: u32, requests: &mut Requests<'_>) {
        for offset in std::mem::take(&mut requests.dynamic_requires) {
            self.graph
                .requirements
                .push(GraphRequirement::DynamicRequire {
                    from: name.into(),
                    offset: offset + base,
                });
        }
        self.graph.imports_at_run_time |=
            !requests.dynamic_imports.is_empty() || !requests.literal_imports.is_empty();
        for offset in std::mem::take(&mut requests.dynamic_imports) {
            self.graph
                .requirements
                .push(GraphRequirement::DynamicImport {
                    from: name.into(),
                    offset: offset + base,
                });
        }
    }

    /// Queues each module a module imports; a specifier that does not resolve is a requirement.
    fn record_imports(&mut self, name: &str, imports: BTreeSet<String>) {
        for specifier in imports {
            let specifier = specifier.as_str();
            if commonjs::is_builtin_specifier(specifier) {
                self.graph.esm_builtins.insert(format!(
                    "node:{}",
                    specifier.strip_prefix("node:").unwrap_or(specifier)
                ));
            }
            match self.host.resolve_dynamic_import(name, specifier) {
                Ok(Some(module)) => {
                    self.pending_modules.insert(module.name.clone(), module);
                }
                Ok(None) => self.graph.requirements.push(GraphRequirement::Unresolved {
                    from: name.into(),
                    specifier: specifier.to_string(),
                    diagnostic: "module request was not resolved".into(),
                }),
                Err(error) => self.graph.requirements.push(GraphRequirement::Unresolved {
                    from: name.into(),
                    specifier: specifier.to_string(),
                    diagnostic: error.message,
                }),
            }
        }
    }

    /// Queues the files that import interop discovered as CommonJS inputs, which were not read.
    /// Their ordinary wrappers and require edges still compile through the same file lifecycle.
    fn queue_asset_files(&mut self) {
        let assets = self.assets.borrow();
        self.pending_files.extend(
            assets
                .files
                .keys()
                .filter(|path| !self.seen_files.contains(*path))
                .cloned(),
        );
    }

    /// Releases the host, then hands the captured assets to the manifest and their files to the
    /// graph.
    fn finish(self) -> Result<DependencyGraph, String> {
        let Discovery {
            manifest,
            host,
            assets,
            mut graph,
            ..
        } = self;
        drop(host);
        let assets = Rc::try_unwrap(assets)
            .map_err(|_| "module graph assets are still borrowed")?
            .into_inner();
        graph.files = assets.files.clone();
        graph.resolutions = assets.resolutions.clone();
        manifest.assets.extend(assets)?;
        Ok(graph)
    }
}

/// Records one request `specifier` of the module `name` at `path`: a builtin is recorded when
/// the module loads it, a resolved file is queued when the module loads it, and a request that
/// does not resolve is a requirement.
fn record_specifier(
    graph: &mut DependencyGraph,
    host: &mut crate::NodeHost,
    pending_files: &mut BTreeSet<PathBuf>,
    name: &str,
    path: &Path,
    specifier: String,
    kind: RequestKind,
) -> Result<(), String> {
    if commonjs::is_builtin_specifier(&specifier) {
        record_builtin(graph, specifier, kind);
        return Ok(());
    }
    let directory = path.parent().ok_or("module has no parent directory")?;
    let resolved = commonjs::with_commonjs_resolver(|resolver| {
        commonjs::resolve_kept(resolver, |resolver| resolver.resolve(directory, &specifier))
    });
    match resolved {
        Ok(resolved) => {
            let target = resolved
                .full_path()
                .canonicalize()
                .map_err(|error| error.to_string())?;
            host.record_module_resolution(path, &specifier, &target)?;
            if matches!(kind, RequestKind::Load) {
                pending_files.insert(target);
            }
        }
        Err(error) => graph.requirements.push(GraphRequirement::Unresolved {
            from: name.into(),
            specifier,
            diagnostic: error.to_string(),
        }),
    }
    Ok(())
}
