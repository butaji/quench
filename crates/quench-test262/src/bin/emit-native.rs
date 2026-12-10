use quench_runtime::native_link::{CATALOG_FILENAME, NativeSupport, REQUIRED_EXPORTS_FILENAME};
use quench_runtime::{ExecutionMode, NativeProgramNamespace, ResidualProgram, SourceKind};
use quench_test262::{HarnessCache, TestMetadata, TestVariant};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

#[path = "emit-native/build.rs"]
mod build;
use build::Build;

const LINK_REPORT_SCHEMA_VERSION: u32 = 1;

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

/// One prepared case: its inputs, the programs compiled from them, and where its outputs go.
struct Case {
    root: PathBuf,
    path: PathBuf,
    variant: TestVariant,
    metadata: TestMetadata,
    support: quench_runtime::NativeImageSupport,
    sdk_report: Option<PathBuf>,
    harness_len: usize,
    programs: quench_test262::NativeCasePrograms,
}

fn run() -> Result<(), String> {
    let args = std::env::args().collect::<Vec<_>>();
    let Some(case) = prepare_case(&args)? else {
        return Ok(());
    };
    emit_case(case)
}

fn prepare_case(args: &[String]) -> Result<Option<Case>, String> {
    const USAGE: &str = "usage: emit-native CASE OUTPUT_DIRECTORY VARIANT HARNESS_DIRECTORY [--dynamic-source|--static] [--sdk-report CARGO_REPORT]";
    let [
        _,
        case_path,
        output_directory,
        variant_name,
        harness_directory,
        trailing @ ..,
    ] = args
    else {
        return Err(USAGE.into());
    };
    let (explicit, sdk_report) = options(trailing).ok_or(USAGE)?;
    let path = PathBuf::from(case_path);
    let root = create_output_root(output_directory)?;
    let original = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut metadata = TestMetadata::parse(&original)?;
    let variant = select_variant(&metadata, variant_name)?;
    metadata.only_strict = variant == TestVariant::Strict;
    let mut cache = HarnessCache::new(PathBuf::from(harness_directory));
    let harness = quench_test262::harness_sources(&metadata, &mut cache)?;
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    let Some(programs) = compile_case(&root, &path, variant, &metadata, &harness, &original)?
    else {
        return Ok(None);
    };
    let support =
        quench_runtime::NativeImageSupport::select(explicit, programs.requires_dynamic_source);
    Ok(Some(Case {
        root,
        path,
        variant,
        metadata,
        support,
        sdk_report,
        harness_len: harness.len(),
        programs,
    }))
}

fn emit_case(case: Case) -> Result<(), String> {
    let sdk = load_sdk(case.sdk_report, case.support)?;
    let sdk_provides = sdk
        .as_ref()
        .is_some_and(NativeSupport::provides_semantic_exports);
    let build = emit_units(&case.root, case.programs, sdk_provides)?;
    let driver_path = write_outputs(&build, &case.root, case.support, &case.metadata)?;
    let units = build.count;
    link_if_sdk(
        sdk,
        build.objects,
        &case.root,
        &driver_path,
        &case.path,
        case.variant,
        case.support,
    )?;
    println!(
        "prepared {} {:?}: {} native units, original harness count {}",
        case.path.display(),
        case.variant,
        units,
        case.harness_len
    );
    Ok(())
}

fn link_if_sdk(
    sdk: Option<NativeSupport>,
    objects: Vec<PathBuf>,
    root: &Path,
    driver_path: &Path,
    path: &Path,
    variant: TestVariant,
    support: quench_runtime::NativeImageSupport,
) -> Result<(), String> {
    match sdk {
        Some(sdk) => link_native(&sdk, objects, root, driver_path, path, variant, support),
        None => Ok(()),
    }
}

/// Creates the empty output directory and returns its canonical path.
fn create_output_root(output_directory: &str) -> Result<PathBuf, String> {
    let root = PathBuf::from(output_directory);
    fs::create_dir(&root).map_err(|e| e.to_string())?;
    root.canonicalize().map_err(|e| e.to_string())
}

fn select_variant(metadata: &TestMetadata, variant_name: &str) -> Result<TestVariant, String> {
    metadata
        .variants()
        .iter()
        .find(|v| v.name() == variant_name)
        .copied()
        .ok_or_else(|| "variant is not declared by test metadata".to_string())
}

fn load_sdk(
    sdk_report: Option<PathBuf>,
    support: quench_runtime::NativeImageSupport,
) -> Result<Option<quench_runtime::native_link::NativeSupport>, String> {
    sdk_report
        .map(|report_path| {
            let report = fs::read_to_string(report_path).map_err(|error| error.to_string())?;
            quench_runtime::native_link::NativeSupport::from_cargo_report(
                &report,
                "quench_test262",
                support,
            )
        })
        .transpose()
}

/// Lowers the prepared programs into the build: the entry, the harness, the modules, and the sources.
fn emit_units(
    root: &Path,
    prepared: quench_test262::NativeCasePrograms,
    sdk_provides_semantic_exports: bool,
) -> Result<Build<'_>, String> {
    let quench_test262::NativeCasePrograms {
        harness: scripts,
        modules,
        source_requests,
        entry,
        entry_module,
        ..
    } = prepared;
    let namespace = NativeProgramNamespace::from_entry(&entry)?;
    let mut build = Build::new(root);
    build.entry(&entry)?;
    build.harness_units(&scripts, &namespace)?;
    build.module_units(&modules, &namespace)?;
    if let Some(module) = entry_module {
        build.module_source(&module, "entry.input")?;
    }
    build.source_units(source_requests, &namespace)?;
    build.close(sdk_provides_semantic_exports);
    Ok(build)
}

/// Writes the catalog, the driver and the link inputs, and returns the driver's path.
fn write_outputs(
    build: &Build<'_>,
    root: &Path,
    support: quench_runtime::NativeImageSupport,
    metadata: &TestMetadata,
) -> Result<PathBuf, String> {
    fs::write(root.join(CATALOG_FILENAME), &build.catalog).map_err(|e| e.to_string())?;
    let driver_path = root.join("driver.rs");
    fs::write(&driver_path, driver_text(build, support, metadata)).map_err(|e| e.to_string())?;
    write_link_inputs(build)?;
    Ok(driver_path)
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
