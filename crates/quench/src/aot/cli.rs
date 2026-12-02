use super::{DependencyGraph, NativeImageInputs, NativeSupport, SourceManifest, jones, variant};
use quench_runtime::{NativeImageSupport, NativeTarget};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    sync::atomic::{AtomicU64, Ordering},
};

const COMPILE_REPORT_VERSION: u64 = 1;
pub(super) const BOOTSTRAP_WORKER_OPTION: &str = "--bootstrap-worker";

/// The compile worker option that runs a native entry's residual program at build time to its
/// first wait for input and saves the run there (`build_rest`).
pub(super) const WAIT_WORKER_OPTION: &str = "--wait-worker";
#[cfg(unix)]
const PRIVATE_BUILD_DIRECTORY_MODE: u32 = 0o700;

const USAGE: &str = "quench compile ENTRY -o BINARY [--report FILE] [--engine-fallback] [--profile experiment|release|iteration|aot-compact] [--sdk-report FILE] [--dynamic-source|--static-source] [--target-cpu x86-64-v2|x86-64-v3|armv8|armv8.2|native] [--target TRIPLE]";
const RETAINED_SUPPORT: &[&str] = &[
    "unpruned Wasm frontend dependencies",
    "unpruned Node host support",
];

#[derive(Clone, Copy)]
enum SourceSupport {
    Automatic,
    Dynamic,
    Static,
}

struct Options {
    entry: PathBuf,
    output: PathBuf,
    report: Option<PathBuf>,
    sdk_report: Option<PathBuf>,
    profile: String,
    engine_fallback: bool,
    support: SourceSupport,
    target: NativeTarget,
}

/// Stores `value` in `slot`, or fails with `message` when the slot already holds one.
fn set_once<T>(slot: &mut Option<T>, value: T, message: &str) -> Result<(), String> {
    if slot.replace(value).is_some() {
        return Err(message.into());
    }
    Ok(())
}

impl Options {
    fn parse(arguments: Vec<String>) -> Result<Self, String> {
        let mut arguments = arguments.into_iter();
        let mut entry = None;
        let mut output = None;
        let mut report = None;
        let mut sdk_report = None;
        let mut profile = None;
        let mut engine_fallback = false;
        let mut support = None;
        let mut target_cpu = None;
        let mut target_triple = None;
        while let Some(argument) = arguments.next() {
            match argument.as_str() {
                "-o" | "--output" | "--report" | "--sdk-report" => {
                    store_path_option(
                        &argument,
                        &mut arguments,
                        (&mut output, &mut report, &mut sdk_report),
                    )?;
                }
                "--profile" | "--target-cpu" | "--target" => {
                    store_text_option(
                        &argument,
                        &mut arguments,
                        (&mut profile, &mut target_cpu, &mut target_triple),
                    )?;
                }
                "--engine-fallback" => engine_fallback = true,
                "--dynamic-source" | "--static-source" => {
                    set_once(
                        &mut support,
                        source_support_flag(&argument),
                        "source support specified more than once",
                    )?;
                }
                option if option.starts_with('-') => {
                    return Err(format!("unknown compile option {option}\n{USAGE}"));
                }
                _ => set_once(
                    &mut entry,
                    PathBuf::from(argument),
                    &format!("multiple entry files\n{USAGE}"),
                )?,
            }
        }
        let profile = checked_profile(profile)?;
        Ok(Self {
            entry: entry.ok_or(USAGE)?,
            output: output.ok_or("compile requires -o BINARY")?,
            report,
            sdk_report,
            profile,
            engine_fallback,
            support: support.unwrap_or(SourceSupport::Automatic),
            target: NativeTarget::from_names(target_cpu.as_deref(), target_triple.as_deref())?,
        })
    }
}

/// The value that follows the valued option `argument`, or the missing-value error.
fn option_value(
    arguments: &mut impl Iterator<Item = String>,
    argument: &str,
) -> Result<String, String> {
    arguments
        .next()
        .ok_or_else(|| format!("missing value for {argument}"))
}

/// Stores a path option's value, one of `(output, report, sdk_report)` by its flag.
fn store_path_option(
    argument: &str,
    arguments: &mut impl Iterator<Item = String>,
    (output, report, sdk_report): (
        &mut Option<PathBuf>,
        &mut Option<PathBuf>,
        &mut Option<PathBuf>,
    ),
) -> Result<(), String> {
    let value = PathBuf::from(option_value(arguments, argument)?);
    match argument {
        "-o" | "--output" => set_once(output, value, "output specified twice"),
        "--report" => set_once(report, value, "report specified twice"),
        "--sdk-report" => set_once(sdk_report, value, "SDK report specified twice"),
        _ => unreachable!(),
    }
}

/// Stores a text option's value, one of `(profile, target_cpu, target_triple)` by its flag.
fn store_text_option(
    argument: &str,
    arguments: &mut impl Iterator<Item = String>,
    (profile, target_cpu, target_triple): (
        &mut Option<String>,
        &mut Option<String>,
        &mut Option<String>,
    ),
) -> Result<(), String> {
    let value = option_value(arguments, argument)?;
    match argument {
        "--profile" => set_once(profile, value, "profile specified twice"),
        "--target-cpu" => set_once(target_cpu, value, "target CPU specified twice"),
        "--target" => set_once(target_triple, value, "target specified twice"),
        _ => unreachable!(),
    }
}

/// The source-support choice a `--dynamic-source` or `--static-source` flag names.
fn source_support_flag(argument: &str) -> SourceSupport {
    if argument == "--dynamic-source" {
        SourceSupport::Dynamic
    } else {
        SourceSupport::Static
    }
}

/// The compile profile: `profile`, or `release` when none was given, if it is a known one.
fn checked_profile(profile: Option<String>) -> Result<String, String> {
    let profile = profile.unwrap_or_else(|| "release".to_owned());
    if !matches!(
        profile.as_str(),
        "experiment" | "release" | "iteration" | "aot-compact"
    ) {
        return Err("compile profile must be experiment, release, iteration or aot-compact".into());
    }
    Ok(profile)
}

enum Work {
    Application(Options),
    Bootstrap {
        program: PathBuf,
        output: PathBuf,
        builtins: Vec<String>,
    },
    Wait {
        program: PathBuf,
        output: PathBuf,
        assumptions: Vec<String>,
    },
    Evaluation {
        entry: PathBuf,
        journal: PathBuf,
        assumptions: Vec<String>,
    },
    Resumption {
        entry: PathBuf,
        rest: PathBuf,
        arguments: Vec<String>,
    },
}

/// The work `arguments` asks for: a worker's job, or the application's options.
fn parse_work(arguments: Vec<String>) -> Result<Work, String> {
    Ok(match arguments.as_slice() {
        [option, program, output, builtins @ ..] if option == BOOTSTRAP_WORKER_OPTION => {
            Work::Bootstrap {
                program: program.into(),
                output: output.into(),
                builtins: builtins.to_vec(),
            }
        }
        [option, program, output, assumptions @ ..] if option == WAIT_WORKER_OPTION => Work::Wait {
            program: program.into(),
            output: output.into(),
            assumptions: assumptions.to_vec(),
        },
        [option, entry, journal, assumptions @ ..]
            if option == super::strict::EVALUATION_WORKER_OPTION =>
        {
            Work::Evaluation {
                entry: entry.into(),
                journal: journal.into(),
                assumptions: assumptions.to_vec(),
            }
        }
        [option, entry, rest, arguments @ ..]
            if option == super::strict::RESUMPTION_WORKER_OPTION =>
        {
            Work::Resumption {
                entry: entry.into(),
                rest: rest.into(),
                arguments: arguments.to_vec(),
            }
        }
        _ => Work::Application(Options::parse(arguments)?),
    })
}

pub fn run(arguments: Vec<String>) -> Result<ExitCode, String> {
    if matches!(arguments.as_slice(), [option] if option == "--help" || option == "-h") {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let work = parse_work(arguments)?;
    std::thread::Builder::new()
        .name("quench-compile".into())
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(move || match work {
            Work::Application(options) => compile(options),
            Work::Bootstrap {
                program,
                output,
                builtins,
            } => build_bootstrap(&program, &output, builtins),
            Work::Wait {
                program,
                output,
                assumptions,
            } => super::image::build_rest(&program, &output, &assumptions),
            Work::Evaluation {
                entry,
                journal,
                assumptions,
            } => super::strict::evaluate(&entry, &journal, &assumptions),
            Work::Resumption {
                entry,
                rest,
                arguments,
            } => super::strict::resume(&entry, &rest, arguments),
        })
        .map_err(|error| error.to_string())?
        .join()
        .unwrap_or_else(|_| Err("compiler worker panicked".into()))
        .map(|()| ExitCode::SUCCESS)
}

fn build_bootstrap(program: &Path, output: &Path, builtins: Vec<String>) -> Result<(), String> {
    if !crate::host::startup_snapshot::native_bootstrap_environment_is_neutral() {
        return Err("native bootstrap worker received process-specific configuration".into());
    }
    let program = quench_runtime::ResidualProgram::read_binary(program)?;
    let mut host = crate::NodeHost::new(vec!["quench".into()]).with_exec_argv(Vec::new())?;
    host.building_snapshot = Some(crate::host::startup_snapshot::SnapshotKind::Bootstrap);
    host.snapshot_builtins = builtins;
    let mut runtime = quench_runtime::Runtime::new(host);
    let bytes =
        runtime.build_snapshot(&program, |host, writer| host.write_snapshot(writer, false))?;
    // The host operations the startup heap holds, from which the image's table starts. No
    // opcodes: the entry's functions lower as they run, to opcodes their bytecode does not name
    // yet, so an image that runs its entry installs every lane row (`resumes_at_rest`).
    let (operations, lazy) = runtime.held_host_operations();
    let held: super::prefix::HeldOperations = (operations, lazy, Vec::new());
    fs::write(
        output.with_extension("operations"),
        serde_json::to_vec(&held).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    let (programs, functions, instructions) = runtime.held_code_size();
    fs::write(
        output.with_extension("code"),
        json!({"programs": programs, "functions": functions, "instructions": instructions})
            .to_string(),
    )
    .map_err(|error| error.to_string())?;
    fs::write(output, bytes).map_err(|error| error.to_string())
}

/// Compiles the entry to `options.output`. The Typed-Jones gate (`aot::jones`) decides whether
/// the program is pure: a pure program writes its replay or residual image. Any other program is
/// refused, and writes nothing, unless `--engine-fallback` asks for the engine image.
fn compile(options: Options) -> Result<(), String> {
    let entry = options
        .entry
        .canonicalize()
        .map_err(|error| format!("{}: {error}", options.entry.display()))?;
    let output = absolute_output(&options.output)?;
    if output.is_dir() {
        return Err("executable destination is a directory".into());
    }
    if output == entry || output.canonicalize().ok().as_ref() == Some(&entry) {
        return Err("compiled output cannot replace its source entry".into());
    }
    let mut manifest = SourceManifest::default();
    let graph = manifest.add_module_graph(&entry)?;
    // The explicit choice wins; otherwise the runtime's source demands decide.
    let explicit = match options.support {
        SourceSupport::Dynamic => Some(NativeImageSupport::DynamicSource),
        SourceSupport::Static => Some(NativeImageSupport::Static),
        SourceSupport::Automatic => None,
    };
    let variant = variant::select(explicit, &graph);
    let support = variant.image_support();
    let report_path = options.report.as_deref().map(absolute_output).transpose()?;
    if report_path.as_ref().is_some_and(|path| path.is_dir()) {
        return Err("report destination is a directory".into());
    }
    check_destinations(
        &output,
        report_path.as_deref(),
        &graph,
        options.sdk_report.as_deref(),
    )?;
    let mut report = compile_report(&entry, &output, &options, variant, support, &graph);
    let work = BuildDirectory::new(output.parent().ok_or("output has no parent")?)?;
    let staged = work.0.join("image");
    match jones::decide(&entry, &staged, &work.0, &graph, &mut report)? {
        jones::Verdict::Replay | jones::Verdict::Residual => {
            publish_pure(&entry, &staged, &output, report_path.as_deref(), &mut report)
        }
        jones::Verdict::Refused(reason) if options.engine_fallback => {
            report["engine_fallback"] = json!({"requested": true, "declined": reason});
            let images = EngineImage {
                entry: &entry,
                output: &output,
                report_path: report_path.as_deref(),
                options: &options,
                variant,
                graph: &graph,
                work: &work,
            };
            engine_image(&images, manifest, &mut report)
        }
        jones::Verdict::Refused(reason) => {
            refuse(&entry, report_path.as_deref(), &mut report, &reason)
        }
    }
}

/// Publishes the pure image `staged` to `output`, with its report.
fn publish_pure(
    entry: &Path,
    staged: &Path,
    output: &Path,
    report_path: Option<&Path>,
    report: &mut Value,
) -> Result<(), String> {
    fs::rename(staged, output).map_err(|error| error.to_string())?;
    report["status"] = json!("compiled");
    write_report(report_path, report)?;
    eprintln!("compiled {} -> {}", entry.display(), output.display());
    Ok(())
}

/// Writes the refusal to the report and fails the compile, naming the reason.
fn refuse(
    entry: &Path,
    report_path: Option<&Path>,
    report: &mut Value,
    reason: &str,
) -> Result<(), String> {
    report["status"] = json!("refused");
    report["reason"] = json!(reason);
    write_report(report_path, report)?;
    Err(format!(
        "quench compile refused {}: not Typed-Jones-pure: {reason}\n(--engine-fallback builds the engine image instead)",
        entry.display()
    ))
}

/// The paths and choices an engine image is built from.
struct EngineImage<'a> {
    entry: &'a Path,
    output: &'a Path,
    report_path: Option<&'a Path>,
    options: &'a Options,
    variant: variant::Variant,
    graph: &'a DependencyGraph,
    work: &'a BuildDirectory,
}

/// The engine image of the program, for `--engine-fallback`: the runtime and its sources, linked
/// against the variant's support. The report records what the pure gate declined.
fn engine_image(
    images: &EngineImage<'_>,
    mut manifest: SourceManifest,
    report: &mut Value,
) -> Result<(), String> {
    let core = images.variant == variant::Variant::Core;
    let support = images.variant.image_support();
    reject_unresolved_requirements(images.graph, support, images.report_path, report)?;
    super::image::capture_bootstrap(core, images.graph, &mut manifest)?;
    report["source_units"] = json!(manifest.units().len());
    report["archived_module_sources"] = json!(manifest.assets().modules.len());
    report["static_import_resolutions"] = json!(manifest.assets().imports.len());
    report["sdk_source_views"] = json!(manifest.assets().views.len());
    let compiled =
        super::image::compile_sources(core, images.graph, images.entry, manifest)?;
    if core {
        report["builtin_families"] = json!(compiled.builtin_families().bits());
    }
    report["native_code_units"] = json!(compiled.units.len());
    report["deferred_syntax_errors"] = json!(compiled.syntax_errors.len());
    let images_directory = images.work.0.join("images");
    let inputs = compiled.emit(
        &images_directory,
        &images.options.target,
        super::compiler::ImageHost::of(core),
    )?;
    // A program that loads no native addon and nothing at run time needs no dynamic interface.
    let inputs = without_unneeded_interface(images.graph, inputs);
    report["self_contained"] = json!(inputs.is_self_contained());
    let native_entry =
        images_directory.join(format!("{}.bin", super::compiler::NATIVE_ENTRY_UNIT));
    let (inputs, held, saved_waits) = super::image::stage_image(
        core,
        false,
        images.graph,
        &images.work.0,
        &native_entry,
        inputs,
        &[],
        report,
    )?;
    link_engine(images, inputs, held, &saved_waits, report)
}

/// Links the staged engine image with its support and publishes it, `engine_image`'s last step.
fn link_engine(
    images: &EngineImage<'_>,
    inputs: NativeImageInputs,
    held: Option<std::collections::BTreeSet<u32>>,
    saved_waits: &[super::image::SavedWait],
    report: &mut Value,
) -> Result<(), String> {
    let core = images.variant == variant::Variant::Core;
    let support = images.variant.image_support();
    let support_report = support_report_text(images.options, support, images.graph)?;
    let support = NativeSupport::from_cargo_report_with_support(&support_report, support)?;
    support.check_build()?;
    report["support_artifacts"] = support.report();
    let staged = images.work.0.join("native-image");
    let audit = super::image::link_image(
        core,
        &support,
        &inputs,
        &images.work.0,
        &staged,
        images.graph,
        held,
        report,
    )?;
    report["semantic_exports"] = json!(audit.semantic_exports());
    report["dynamic_interface"] = json!(audit.dynamic_interface);
    report["footprint_before_symbol_removal"] = json!(audit.footprint);
    let dumps = super::image::dump_saved_waits(&staged, saved_waits, &images.work.0, report);
    remove_offline_symbols_unless_kept(&staged, report)?;
    if !dumps.is_empty() {
        super::image_dump::append(&staged, &dumps)?;
    }
    report["native_dependencies"] = json!(super::image::native_dependencies(&staged)?);
    report["status"] = json!("compiled");
    publish_image(&staged, images.output, images.report_path, report)?;
    eprintln!("compiled {} -> {}", images.entry.display(), images.output.display());
    Ok(())
}

mod image_output;
use image_output::*;
mod build;
use build::*;
mod build_directory;
use build_directory::*;
mod reports;
use reports::*;
#[cfg(test)]
mod tests;
