use quench_runtime::native_link::{CATALOG_FILENAME, REQUIRED_EXPORTS_FILENAME};
use quench_runtime::{
    ExecutionMode, NativeProgramNamespace, NativeSourceCompilation, ResidualProgram, SourceKind,
};
use quench_test262::{HarnessCache, TestMetadata, TestVariant};
use std::{
    collections::BTreeSet,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};
const LINK_REPORT_SCHEMA_VERSION: u32 = 1;

fn emit(
    program: &ResidualProgram,
    index: usize,
    root: &Path,
    namespace: Option<&NativeProgramNamespace>,
    exports: &mut BTreeSet<String>,
    objects: &mut Vec<PathBuf>,
) -> Result<(String, String, String), String> {
    program.freeze_native_diagnostics();
    let label = format!("test262_linked_{index}");
    let module = quench_layers::engine::lower_native_js_module(program, &label)?;
    let symbol = module.entry_table_symbol().to_owned();
    for f in &module.functions {
        if let quench_layers::engine::NativeFunction::Import { name, .. } = f {
            exports.insert(name.clone());
        }
    }
    let object = root.join(format!("unit_{index}.o"));
    fs::write(
        &object,
        quench_layers::engine::emit_native_module(&label, module.functions, module.data)?,
    )
    .map_err(|e| e.to_string())?;
    objects.push(object);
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
    let harness_dir = PathBuf::from(harness_directory);
    let mut cache = HarnessCache::new(harness_dir);
    let harness = quench_test262::harness_sources(&metadata, &mut cache)?;
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    let source = quench_test262::script_source(&original, metadata.only_strict);
    let mut host = quench_test262::Test262RuntimeHost::new(ExecutionMode::NativeOnly);
    let prepared = host.prepare_native_programs_typed(
        &harness,
        &source,
        path.to_str().ok_or("test path must be UTF-8")?,
        if metadata.is_module {
            SourceKind::Module
        } else {
            SourceKind::Script
        },
    );
    let prepared = match prepared {
        Err(error) if error.expected_syntax_negative(&metadata) => {
            let report = serde_json::json!({"schema_version":quench_test262::NATIVE_COMPILE_REPORT_SCHEMA,"outcome":quench_test262::EXPECTED_COMPILER_NEGATIVE,
                "test":path,"variant":variant.name(),"expected_phase":metadata.negative_phase,"expected_type":metadata.negative_type,
                "observed_type":"SyntaxError","observed_site":match &error {quench_test262::runtime_host::NativePreparationError::Source {site,..}=>format!("{site:?}"),_=>unreachable!()},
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
            return Ok(());
        }
        Err(error) => return Err(error.to_string()),
        Ok(_) if matches!(metadata.negative_phase.as_deref(), Some("parse" | "early")) => {
            return Err("expected frontend rejection was not produced".into());
        }
        Ok(prepared) => prepared,
    };
    let support =
        quench_runtime::NativeImageSupport::select(explicit, prepared.requires_dynamic_source);
    let sdk = sdk_report
        .map(|path| {
            let report = fs::read_to_string(path).map_err(|error| error.to_string())?;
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
    let mut exports = BTreeSet::new();
    let mut objects = Vec::new();
    let (entry_metadata, entry_symbol, _) =
        emit(&entry, 0, &root, None, &mut exports, &mut objects)?;
    let mut catalog = format!(
        "quench_runtime::linked_native_sources!{{host quench_test262::Test262RuntimeHost; entry bind_entry: entry_table => ({entry_symbol:?},{entry_metadata:?}); resolver resolve {{\n"
    );
    let mut binders = String::new();
    let mut count = 1;
    for (i, script) in scripts.iter().enumerate() {
        let (meta, symbol, source) = emit(
            script,
            count,
            &root,
            Some(&namespace),
            &mut exports,
            &mut objects,
        )?;
        let key = format!("<linked-harness:{i}>");
        writeln!(
            catalog,
            "unit_{count}_table => ({symbol:?},{meta:?},{key:?},[],source {source}),"
        )
        .unwrap();
        writeln!(binders,"unsafe{{resolve(&namespace,{key:?},&[])}}.map_err(source_error)?.ok_or(\"missing harness\")?,").unwrap();
        count += 1;
    }
    let mut module_binders = String::new();
    let mut source_binders = String::new();
    for (i, (module, program)) in modules.iter().enumerate() {
        let (meta, symbol, source) = emit(
            program,
            count,
            &root,
            Some(&namespace),
            &mut exports,
            &mut objects,
        )?;
        let key = format!("<linked-module:{i}>");
        writeln!(
            catalog,
            "unit_{count}_table => ({symbol:?},{meta:?},{key:?},[],source {source}),"
        )
        .unwrap();
        writeln!(module_binders,"unsafe{{resolve(&namespace,{key:?},&[])}}.map_err(source_error)?.ok_or(\"missing module\")?,").unwrap();
        count += 1;
        let file = root.join(format!("module_{i}.input"));
        fs::write(&file, module.bytes()).map_err(|e| e.to_string())?;
        writeln!(
            source_binders,
            "quench_runtime::ModuleSource::from_bytes({:?},include_bytes!({:?}).to_vec()),",
            module.name,
            file.to_str().unwrap()
        )
        .unwrap();
    }
    if let Some(module) = entry_module {
        let file = root.join("entry.input");
        fs::write(&file, module.bytes()).map_err(|e| e.to_string())?;
        writeln!(
            source_binders,
            "quench_runtime::ModuleSource::from_bytes({:?},include_bytes!({:?}).to_vec()),",
            module.name,
            file.to_str().unwrap()
        )
        .unwrap();
    }
    let mut errors = String::new();
    for (key, compilation) in source_requests {
        let parts = key
            .parts()
            .map(|p| format!("{p:?}"))
            .collect::<Vec<_>>()
            .join(",");
        match compilation {
            NativeSourceCompilation::Program(program) => {
                let (meta, symbol, source) = emit(
                    &program,
                    count,
                    &root,
                    Some(&namespace),
                    &mut exports,
                    &mut objects,
                )?;
                writeln!(
                    catalog,
                    "unit_{count}_table => ({symbol:?},{meta:?},{:?},[{parts}],source {source}),",
                    key.name()
                )
                .unwrap();
                count += 1;
            }
            NativeSourceCompilation::SyntaxError(message) => {
                writeln!(errors, "({:?},[{parts}]) => {message:?},", key.name()).unwrap();
            }
        }
    }
    writeln!(catalog, "}} errors {{{errors}}}}}").unwrap();
    writeln!(
        catalog,
        "const _:()=assert!(quench_runtime::ResidualProgram::RUNTIME_ABI_FINGERPRINT=={:#x});",
        ResidualProgram::RUNTIME_ABI_FINGERPRINT
    )
    .unwrap();
    let operations = exports
        .iter()
        .map(|name| format!("{name:?}"))
        .collect::<Vec<_>>()
        .join(",");
    if !sdk
        .as_ref()
        .is_some_and(|sdk| sdk.provides_semantic_exports())
    {
        writeln!(catalog,"quench_runtime::export_native_js_operations!(quench_test262::Test262RuntimeHost,semantic_exports,[{operations}]);").unwrap();
    }
    fs::write(root.join(CATALOG_FILENAME), catalog).map_err(|e| e.to_string())?;
    let option = |s: &Option<String>| {
        s.as_ref()
            .map(|s| format!("Some({s:?}.into())"))
            .unwrap_or("None".into())
    };
    let driver = format!(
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
        catalog = root.join(CATALOG_FILENAME).to_str().unwrap(),
        binders = binders,
        module_binders = module_binders,
        source_binders = source_binders,
        is_module = metadata.is_module,
        is_async = metadata.is_async,
        can_block = metadata.can_block,
        strict = metadata.only_strict,
        phase = option(&metadata.negative_phase),
        negative = option(&metadata.negative_type)
    );
    let driver_path = root.join("driver.rs");
    fs::write(&driver_path, driver).map_err(|e| e.to_string())?;
    fs::write(
        root.join(REQUIRED_EXPORTS_FILENAME),
        exports.iter().cloned().collect::<Vec<_>>().join("\n") + "\n",
    )
    .map_err(|error| error.to_string())?;
    let prefix = if cfg!(target_os = "macos") { "_" } else { "" };
    let exports_text = std::iter::once(format!("{prefix}main"))
        .chain(exports.into_iter().map(|name| format!("{prefix}{name}")))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(root.join("exports.txt"), exports_text).map_err(|e| e.to_string())?;
    fs::write(root.join("units.txt"), count.to_string()).map_err(|e| e.to_string())?;
    if let Some(sdk) = sdk {
        use quench_runtime::native_link::{NativeImageInputs, remove_offline_symbols};
        let inputs = NativeImageInputs::new(root.clone(), objects, BTreeSet::new());
        let executable = root.join("native-test");
        let staged = root.join("native-test-linking");
        let audit = sdk.link_audited(&inputs, &driver_path, &staged)?;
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
        fs::rename(staged, executable).map_err(|error| error.to_string())?;
    }
    println!(
        "prepared {} {:?}: {} native units, original harness count {}",
        path.display(),
        variant,
        count,
        harness.len()
    );
    Ok(())
}
