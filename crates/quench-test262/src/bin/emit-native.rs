use quench_runtime::native_link::{CATALOG_FILENAME, REQUIRED_EXPORTS_FILENAME};
use quench_runtime::{
    ExecutionMode, NativeProgramNamespace, NativeSourceCompilation, ResidualProgram, SourceKind,
};
use quench_test262::{HarnessCache, TestMetadata, TestVariant};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};
const LINK_REPORT_SCHEMA_VERSION: u32 = 1;

/// The native units one case emits: their exports and objects, and the catalog text that binds them.
struct Build<'a> {
    root: &'a Path,
    /// The next unit index; the entry is unit 0 and the others number from 1.
    count: usize,
    exports: BTreeSet<String>,
    objects: Vec<PathBuf>,
    catalog: String,
    binders: String,
    module_binders: String,
    source_binders: String,
    errors: String,
}

impl<'a> Build<'a> {
    fn new(root: &'a Path) -> Self {
        Self {
            root,
            count: 1,
            exports: BTreeSet::new(),
            objects: Vec::new(),
            catalog: String::new(),
            binders: String::new(),
            module_binders: String::new(),
            source_binders: String::new(),
            errors: String::new(),
        }
    }

    /// Lower one program to a native unit: its object, its metadata file, and its `source` literal.
    fn unit(
        &mut self,
        program: &ResidualProgram,
        index: usize,
        namespace: Option<&NativeProgramNamespace>,
    ) -> Result<(String, String, String), String> {
        let root = self.root;
        program.freeze_native_diagnostics();
        let label = format!("test262_linked_{index}");
        let module = quench_layers::engine::lower_native_js_module(program, &label)?;
        let symbol = module.entry_table_symbol().to_owned();
        for f in &module.functions {
            if let quench_layers::engine::NativeFunction::Import { name, .. } = f {
                self.exports.insert(name.clone());
            }
        }
        let object = root.join(format!("unit_{index}.o"));
        fs::write(
            &object,
            quench_layers::engine::emit_native_module(&label, module.functions, module.data)?,
        )
        .map_err(|e| e.to_string())?;
        self.objects.push(object);
        let metadata = root.join(format!("unit_{index}.bin"));
        if let Some(namespace) = namespace {
            fs::write(&metadata, namespace.encode_with_external_source(program)?)
                .map_err(|e| e.to_string())?;
        } else {
            program.write_binary(&metadata)?;
        }
        let source = source_literal(program, namespace, root, index)?;
        Ok((metadata.to_str().unwrap().into(), symbol, source))
    }

    /// Emit the entry program as unit 0 and open the catalog that binds every unit.
    fn entry(&mut self, entry: &ResidualProgram) -> Result<(), String> {
        let (entry_metadata, entry_symbol, _) = self.unit(entry, 0, None)?;
        self.catalog = format!(
            "quench_runtime::linked_native_sources!{{host quench_test262::Test262RuntimeHost; entry bind_entry: entry_table => ({entry_symbol:?},{entry_metadata:?}); resolver resolve {{\n"
        );
        Ok(())
    }

    fn harness_units(
        &mut self,
        scripts: &[ResidualProgram],
        namespace: &NativeProgramNamespace,
    ) -> Result<(), String> {
        for (i, script) in scripts.iter().enumerate() {
            let index = self.count;
            let (meta, symbol, source) = self.unit(script, index, Some(namespace))?;
            let key = format!("<linked-harness:{i}>");
            writeln!(
                self.catalog,
                "unit_{index}_table => ({symbol:?},{meta:?},{key:?},[],source {source}),"
            )
            .unwrap();
            writeln!(self.binders,"unsafe{{resolve(&namespace,{key:?},&[])}}.map_err(source_error)?.ok_or(\"missing harness\")?,").unwrap();
            self.count += 1;
        }
        Ok(())
    }

    fn module_units(
        &mut self,
        modules: &[(quench_runtime::ModuleSource, ResidualProgram)],
        namespace: &NativeProgramNamespace,
    ) -> Result<(), String> {
        for (i, (module, program)) in modules.iter().enumerate() {
            let index = self.count;
            let (meta, symbol, source) = self.unit(program, index, Some(namespace))?;
            let key = format!("<linked-module:{i}>");
            writeln!(
                self.catalog,
                "unit_{index}_table => ({symbol:?},{meta:?},{key:?},[],source {source}),"
            )
            .unwrap();
            writeln!(self.module_binders,"unsafe{{resolve(&namespace,{key:?},&[])}}.map_err(source_error)?.ok_or(\"missing module\")?,").unwrap();
            self.count += 1;
            self.module_source(module, &format!("module_{i}.input"))?;
        }
        Ok(())
    }

    /// Write a module's exact input beside the unit and bind it as a module source.
    fn module_source(
        &mut self,
        module: &quench_runtime::ModuleSource,
        file_name: &str,
    ) -> Result<(), String> {
        let file = self.root.join(file_name);
        fs::write(&file, module.bytes()).map_err(|e| e.to_string())?;
        writeln!(
            self.source_binders,
            "quench_runtime::ModuleSource::from_bytes({:?},include_bytes!({:?}).to_vec()),",
            module.name,
            file.to_str().unwrap()
        )
        .unwrap();
        Ok(())
    }

    /// Emit each source request: a program joins the catalog, a syntax error becomes a catalog error.
    fn source_units(
        &mut self,
        requests: BTreeMap<quench_runtime::NativeSourceKey, NativeSourceCompilation>,
        namespace: &NativeProgramNamespace,
    ) -> Result<(), String> {
        for (key, compilation) in requests {
            let parts = key
                .parts()
                .map(|p| format!("{p:?}"))
                .collect::<Vec<_>>()
                .join(",");
            match compilation {
                NativeSourceCompilation::Program(program) => {
                    let index = self.count;
                    let (meta, symbol, source) = self.unit(&program, index, Some(namespace))?;
                    writeln!(
                        self.catalog,
                        "unit_{index}_table => ({symbol:?},{meta:?},{:?},[{parts}],source {source}),",
                        key.name()
                    )
                    .unwrap();
                    self.count += 1;
                }
                NativeSourceCompilation::SyntaxError(message) => {
                    writeln!(self.errors, "({:?},[{parts}]) => {message:?},", key.name()).unwrap();
                }
            }
        }
        Ok(())
    }

    /// Close the catalog: its error table, the ABI assertion, and the semantic exports unless the
    /// SDK provides them.
    fn close(&mut self, sdk_provides_semantic_exports: bool) {
        writeln!(self.catalog, "}} errors {{{}}}}}", self.errors).unwrap();
        writeln!(
            self.catalog,
            "const _:()=assert!(quench_runtime::ResidualProgram::RUNTIME_ABI_FINGERPRINT=={:#x});",
            ResidualProgram::RUNTIME_ABI_FINGERPRINT
        )
        .unwrap();
        if !sdk_provides_semantic_exports {
            let operations = self
                .exports
                .iter()
                .map(|name| format!("{name:?}"))
                .collect::<Vec<_>>()
                .join(",");
            writeln!(self.catalog,"quench_runtime::export_native_js_operations!(quench_test262::Test262RuntimeHost,semantic_exports,[{operations}]);").unwrap();
        }
    }
}

/// The `source` the emitted unit gives: `Some(include_str!(..))` of the program's source, written
/// beside the unit, when the unit has a namespace and the program has a source; else `None`.
fn source_literal(
    program: &ResidualProgram,
    namespace: Option<&NativeProgramNamespace>,
    root: &Path,
    index: usize,
) -> Result<String, String> {
    if namespace.is_none() {
        return Ok("None".into());
    }
    let Some(text) = program.source_text() else {
        return Ok("None".into());
    };
    let path = root.join(format!("unit_{index}.source"));
    fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(format!("Some(include_str!({:?}))", path.to_str().unwrap()))
}

fn main() -> Result<(), String> {
    std::thread::Builder::new()
        .name("test262-emit".into())
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(run)
        .map_err(|error| error.to_string())?
        .join()
        .map_err(|_| "native test compilation panicked".to_owned())?
}

/// The explicit support choice and the Cargo artifact report of the SDK to link.
fn options(
    trailing: &[String],
) -> Option<(Option<quench_runtime::NativeImageSupport>, Option<PathBuf>)> {
    let (mut explicit, mut sdk_report) = (None, None);
    let mut options = trailing.iter();
    while let Some(option) = options.next() {
        match option.as_str() {
            "--dynamic-source" => {
                explicit = Some(quench_runtime::NativeImageSupport::DynamicSource)
            }
            "--static" => explicit = Some(quench_runtime::NativeImageSupport::Static),
            "--sdk-report" if sdk_report.is_none() => {
                sdk_report = Some(PathBuf::from(options.next()?))
            }
            _ => return None,
        }
    }
    Some((explicit, sdk_report))
}

fn run() -> Result<(), String> {
    let args = std::env::args().collect::<Vec<_>>();
    const USAGE: &str = "usage: emit-native CASE OUTPUT_DIRECTORY VARIANT HARNESS_DIRECTORY [--dynamic-source|--static] [--sdk-report CARGO_REPORT]";
    let [
        _,
        case_path,
        output_directory,
        variant_name,
        harness_directory,
        trailing @ ..,
    ] = args.as_slice()
    else {
        return Err(USAGE.into());
    };
    let (explicit, sdk_report) = options(trailing).ok_or(USAGE)?;
    let path = PathBuf::from(case_path);
    let root = PathBuf::from(output_directory);
    fs::create_dir(&root).map_err(|e| e.to_string())?;
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let original = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut metadata = TestMetadata::parse(&original)?;
    let variants = metadata.variants();
    let variant = *variants
        .iter()
        .find(|v| v.name() == variant_name.as_str())
        .ok_or("variant is not declared by test metadata")?;
    metadata.only_strict = variant == TestVariant::Strict;
    let mut cache = HarnessCache::new(PathBuf::from(harness_directory));
    let harness = quench_test262::harness_sources(&metadata, &mut cache)?;
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    let Some(prepared) = compile_case(&root, &path, variant, &metadata, &harness, &original)?
    else {
        return Ok(());
    };
    let support =
        quench_runtime::NativeImageSupport::select(explicit, prepared.requires_dynamic_source);
    let sdk = sdk_report
        .map(|report_path| {
            let report = fs::read_to_string(report_path).map_err(|error| error.to_string())?;
            quench_runtime::native_link::NativeSupport::from_cargo_report(
                &report,
                "quench_test262",
                support,
            )
        })
        .transpose()?;
    let quench_test262::NativeCasePrograms {
        harness: scripts,
        modules,
        source_requests,
        entry,
        entry_module,
        ..
    } = prepared;
    let namespace = NativeProgramNamespace::from_entry(&entry)?;
    let mut build = Build::new(&root);
    build.entry(&entry)?;
    build.harness_units(&scripts, &namespace)?;
    build.module_units(&modules, &namespace)?;
    if let Some(module) = entry_module {
        build.module_source(&module, "entry.input")?;
    }
    build.source_units(source_requests, &namespace)?;
    build.close(
        sdk.as_ref()
            .is_some_and(|sdk| sdk.provides_semantic_exports()),
    );
    fs::write(root.join(CATALOG_FILENAME), &build.catalog).map_err(|e| e.to_string())?;
    let driver_path = root.join("driver.rs");
    fs::write(&driver_path, driver_text(&build, support, &metadata)).map_err(|e| e.to_string())?;
    write_link_inputs(&build)?;
    if let Some(sdk) = sdk {
        link_native(
            &sdk,
            build.objects,
            &root,
            &driver_path,
            &path,
            variant,
            support,
        )?;
    }
    println!(
        "prepared {} {:?}: {} native units, original harness count {}",
        path.display(),
        variant,
        build.count,
        harness.len()
    );
    Ok(())
}

/// Compile the case's programs. An expected compiler rejection is written as the case's report and
/// yields `None`.
fn compile_case(
    root: &Path,
    path: &Path,
    variant: TestVariant,
    metadata: &TestMetadata,
    harness: &[&str],
    original: &str,
) -> Result<Option<quench_test262::NativeCasePrograms>, String> {
    let source = quench_test262::script_source(original, metadata.only_strict);
    let mut host = quench_test262::Test262RuntimeHost::new(ExecutionMode::NativeOnly);
    let prepared = host.prepare_native_programs_typed(
        harness,
        &source,
        path.to_str().ok_or("test path must be UTF-8")?,
        if metadata.is_module {
            SourceKind::Module
        } else {
            SourceKind::Script
        },
    );
    match prepared {
        Err(error) if error.expected_syntax_negative(metadata) => {
            write_expected_negative(root, path, variant, metadata, &error)?;
            Ok(None)
        }
        Err(error) => Err(error.to_string()),
        Ok(_) if matches!(metadata.negative_phase.as_deref(), Some("parse" | "early")) => {
            Err("expected frontend rejection was not produced".into())
        }
        Ok(prepared) => Ok(Some(prepared)),
    }
}

fn write_expected_negative(
    root: &Path,
    path: &Path,
    variant: TestVariant,
    metadata: &TestMetadata,
    error: &quench_test262::runtime_host::NativePreparationError,
) -> Result<(), String> {
    let observed_site = match error {
        quench_test262::runtime_host::NativePreparationError::Source { site, .. } => {
            format!("{site:?}")
        }
        _ => unreachable!(),
    };
    let report = serde_json::json!({"schema_version":quench_test262::NATIVE_COMPILE_REPORT_SCHEMA,"outcome":quench_test262::EXPECTED_COMPILER_NEGATIVE,
        "test":path,"variant":variant.name(),"expected_phase":metadata.negative_phase,"expected_type":metadata.negative_type,
        "observed_type":"SyntaxError","observed_site":observed_site,
        "diagnostic":error.to_string(),"native_objects":0});
    fs::write(
        root.join(quench_test262::NATIVE_COMPILE_REPORT_FILENAME),
        serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    println!(
        "compiled expected negative {} {:?}",
        path.display(),
        variant
    );
    Ok(())
}

/// The driver crate that binds the catalog and runs the case under the chosen support.
fn driver_text(
    build: &Build<'_>,
    support: quench_runtime::NativeImageSupport,
    metadata: &TestMetadata,
) -> String {
    format!(
        r#"
use quench_test262::Test262Host;
const SUPPORT:quench_runtime::NativeImageSupport=quench_runtime::NativeImageSupport::{support:?};
const _:()=assert!(SUPPORT.is_available());
include!({catalog:?});
fn source_error(error:quench_runtime::NativeSourceError)->String{{format!("{{error:?}}")}}
fn run()->Result<(),String>{{
 let entry=unsafe{{bind_entry()}}?;let namespace=quench_runtime::NativeProgramNamespace::from_entry(entry.residual())?;
 let harness=vec![{binders}];
 let graph=quench_test262::LinkedCasePrograms{{harness,modules:vec![{module_binders}],entry,module_sources:vec![{source_binders}]}};
 let metadata=quench_test262::TestMetadata{{is_module:{is_module},is_async:{is_async},can_block:{can_block},only_strict:{strict},negative_phase:{phase},negative_type:{negative},..Default::default()}};
 let mut host=quench_test262::Test262RuntimeHost::new(quench_runtime::ExecutionMode::NativeOnly).with_native_support(Some(SUPPORT))?;host.configure(&metadata);
 let completion=host.execute_linked_programs(graph,move|name,parts|unsafe{{resolve(&namespace,name,parts)}});
 match quench_test262::classify_test_outcome(quench_test262::execution_outcome(completion),&metadata){{quench_test262::TestOutcome::Pass=>Ok(()),quench_test262::TestOutcome::Fail{{reason}}=>Err(reason)}}
}}
fn main()->std::process::ExitCode{{match run(){{Ok(())=>std::process::ExitCode::SUCCESS,Err(error)=>{{eprintln!("{{error}}");std::process::ExitCode::FAILURE}}}}}}
"#,
        support = support,
        catalog = build.root.join(CATALOG_FILENAME).to_str().unwrap(),
        binders = build.binders,
        module_binders = build.module_binders,
        source_binders = build.source_binders,
        is_module = metadata.is_module,
        is_async = metadata.is_async,
        can_block = metadata.can_block,
        strict = metadata.only_strict,
        phase = option_literal(&metadata.negative_phase),
        negative = option_literal(&metadata.negative_type)
    )
}

/// An optional string as the Rust expression `Some(..)` or `None` in the driver source.
fn option_literal(value: &Option<String>) -> String {
    value
        .as_ref()
        .map(|s| format!("Some({s:?}.into())"))
        .unwrap_or("None".into())
}

/// The input lists the native link consumes: the required exports, the exports manifest, and the unit count.
fn write_link_inputs(build: &Build<'_>) -> Result<(), String> {
    let root = build.root;
    fs::write(
        root.join(REQUIRED_EXPORTS_FILENAME),
        build.exports.iter().cloned().collect::<Vec<_>>().join("\n") + "\n",
    )
    .map_err(|error| error.to_string())?;
    let prefix = if cfg!(target_os = "macos") { "_" } else { "" };
    let exports_text = std::iter::once(format!("{prefix}main"))
        .chain(build.exports.iter().map(|name| format!("{prefix}{name}")))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(root.join("exports.txt"), exports_text).map_err(|e| e.to_string())?;
    fs::write(root.join("units.txt"), build.count.to_string()).map_err(|e| e.to_string())
}

/// Link the emitted objects with the driver into the native test executable, and write its report.
fn link_native(
    sdk: &quench_runtime::native_link::NativeSupport,
    objects: Vec<PathBuf>,
    root: &Path,
    driver_path: &Path,
    path: &Path,
    variant: TestVariant,
    support: quench_runtime::NativeImageSupport,
) -> Result<(), String> {
    use quench_runtime::native_link::{NativeImageInputs, remove_offline_symbols};
    let inputs = NativeImageInputs::new(root.to_path_buf(), objects, BTreeSet::new());
    let executable = root.join("native-test");
    let staged = root.join("native-test-linking");
    let audit = sdk.link_audited(&inputs, driver_path, &staged)?;
    let payload = remove_offline_symbols(&staged)?;
    let report = serde_json::json!({
        "schema_version": LINK_REPORT_SCHEMA_VERSION, "test": path, "variant": variant.name(),
        "binary": executable, "dynamic_source": support.allows_dynamic_source(),
        "payload_minimal": false, "support_artifacts": sdk.report(),
        "dynamic_interface": audit.dynamic_interface, "payload_reduction": payload,
    });
    fs::write(
        root.join("link-report.json"),
        serde_json::to_vec_pretty(&report).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    fs::rename(staged, executable).map_err(|error| error.to_string())
}
