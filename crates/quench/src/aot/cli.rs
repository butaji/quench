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

const USAGE: &str = "quench compile ENTRY -o BINARY [--report FILE] [--profile experiment|release|iteration|aot-compact] [--sdk-report FILE] [--dynamic-source|--static-source] [--target-cpu x86-64-v2|x86-64-v3|armv8|armv8.2|native] [--target TRIPLE]";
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

/// The option values a command line gives, before they are checked against each other.
#[derive(Default)]
struct RawOptions {
    entry: Option<PathBuf>,
    output: Option<PathBuf>,
    report: Option<PathBuf>,
    sdk_report: Option<PathBuf>,
    profile: Option<String>,
    support: Option<SourceSupport>,
    target_cpu: Option<String>,
    target_triple: Option<String>,
}

impl RawOptions {
    fn collect(arguments: Vec<String>) -> Result<Self, String> {
        let mut raw = Self::default();
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            raw.accept(argument, &mut arguments)?;
        }
        Ok(raw)
    }

    /// Stores the option `argument`, with its value from `arguments`, or the entry file it names.
    fn accept(
        &mut self,
        argument: String,
        arguments: &mut impl Iterator<Item = String>,
    ) -> Result<(), String> {
        match argument.as_str() {
            "-o" | "--output" | "--report" | "--sdk-report" | "--profile" | "--target-cpu"
            | "--target" => {
                let value = option_value(arguments, &argument)?;
                self.store_value(&argument, value)
            }
            "--dynamic-source" | "--static-source" => set_once(
                &mut self.support,
                source_support_flag(&argument),
                "source support specified more than once",
            ),
            option if option.starts_with('-') => {
                Err(format!("unknown compile option {option}\n{USAGE}"))
            }
            _ => set_once(
                &mut self.entry,
                PathBuf::from(argument),
                &format!("multiple entry files\n{USAGE}"),
            ),
        }
    }

    /// Stores the value of the valued option `argument`, given once.
    fn store_value(&mut self, argument: &str, value: String) -> Result<(), String> {
        match argument {
            "-o" | "--output" => set_once(&mut self.output, value.into(), "output specified twice"),
            "--report" => set_once(&mut self.report, value.into(), "report specified twice"),
            "--sdk-report" => set_once(
                &mut self.sdk_report,
                value.into(),
                "SDK report specified twice",
            ),
            "--profile" => set_once(&mut self.profile, value, "profile specified twice"),
            "--target-cpu" => set_once(&mut self.target_cpu, value, "target CPU specified twice"),
            _ => set_once(&mut self.target_triple, value, "target specified twice"),
        }
    }
}

impl Options {
    fn parse(arguments: Vec<String>) -> Result<Self, String> {
        let raw = RawOptions::collect(arguments)?;
        let profile = checked_profile(raw.profile)?;
        Ok(Self {
            entry: raw.entry.ok_or(USAGE)?,
            output: raw.output.ok_or("compile requires -o BINARY")?,
            report: raw.report,
            sdk_report: raw.sdk_report,
            profile,
            support: raw.support.unwrap_or(SourceSupport::Automatic),
            target: NativeTarget::from_names(
                raw.target_cpu.as_deref(),
                raw.target_triple.as_deref(),
            )?,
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

/// Compiles the entry to `options.output`, as `quench` runs it. The Typed-Jones gate (`aot::jones`)
/// decides whether the program is pure: a pure program writes its replay or residual image. Any other
/// program writes the engine image, which runs the residual `quench` would run first (`engine_image`).
/// The source entry and the output file of a compile, which may not be one another.
fn destinations(options: &Options) -> Result<(PathBuf, PathBuf), String> {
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
    Ok((entry, output))
}

/// The report file a compile writes, if one was given.
fn report_destination(options: &Options) -> Result<Option<PathBuf>, String> {
    let report_path = options.report.as_deref().map(absolute_output).transpose()?;
    if report_path.as_ref().is_some_and(|path| path.is_dir()) {
        return Err("report destination is a directory".into());
    }
    Ok(report_path)
}

/// The image variant of a compile: the explicit choice wins; otherwise the runtime's source
/// demands decide.
fn select_variant(options: &Options, graph: &DependencyGraph) -> variant::Variant {
    let explicit = match options.support {
        SourceSupport::Dynamic => Some(NativeImageSupport::DynamicSource),
        SourceSupport::Static => Some(NativeImageSupport::Static),
        SourceSupport::Automatic => None,
    };
    variant::select(explicit, graph)
}

fn compile(options: Options) -> Result<(), String> {
    // A compile is a throughput run: its analysis clones and frees small values by the million.
    quench_alloc::QuenchAlloc::enable();
    let (entry, output) = destinations(&options)?;
    let mut manifest = SourceManifest::default();
    let graph = manifest.add_module_graph(&entry)?;
    let variant = select_variant(&options, &graph);
    let support = variant.image_support();
    let report_path = report_destination(&options)?;
    check_destinations(
        &output,
        report_path.as_deref(),
        &graph,
        options.sdk_report.as_deref(),
    )?;
    let mut report = compile_report(&entry, &output, &options, variant, support, &graph);
    let work = BuildDirectory::new(output.parent().ok_or("output has no parent")?)?;
    let images = EngineImage {
        entry: &entry,
        output: &output,
        report_path: report_path.as_deref(),
        options: &options,
        variant,
        graph: &graph,
        work: &work,
    };
    write_image(&images, manifest, &mut report)
}

/// Writes the image a compile decided on: the pure image the Typed-Jones gate accepts, else the
/// engine image.
fn write_image(
    images: &EngineImage<'_>,
    manifest: SourceManifest,
    report: &mut Value,
) -> Result<(), String> {
    let staged = images.work.0.join("image");
    let verdict = jones::decide(
        images.entry,
        &staged,
        &images.work.0,
        images.graph,
        &images.options.target,
        report,
    )?;
    match verdict {
        jones::Verdict::Replay | jones::Verdict::Residual => publish_pure(
            images.entry,
            &staged,
            images.output,
            images.report_path,
            report,
        ),
        jones::Verdict::Refused(reason) => {
            report["engine_fallback"] = json!({"declined": reason});
            engine_image(images, manifest, report)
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

mod engine;
use engine::*;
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
