//! Image staging: the sources an image compiles, the host services and bootstrap it links, the
//! runs it saves at their first wait for input, and the driver its executable is linked from.

use super::cli::{BOOTSTRAP_WORKER_OPTION, WAIT_WORKER_OPTION};
use super::{CompiledSources, DependencyGraph, NativeSupport, SourceManifest};
use quench_runtime::bitset::BitSet;
use quench_runtime::native_link::{NativeImageInputs, NativeLinkAudit};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

mod dumps;
pub(crate) use dumps::finish_dumps;
pub(super) use dumps::*;
mod graph_queries;
use graph_queries::*;
mod helpers;
use helpers::*;
mod symbols;
use symbols::dumped_symbol;

/// Stage the Node bootstrap's source units for a Node image; a core image runs no bootstrap.
pub(super) fn capture_bootstrap(
    core: bool,
    graph: &DependencyGraph,
    manifest: &mut SourceManifest,
) -> Result<(), String> {
    if !core {
        manifest.extend(SourceManifest::capture_for_graph(graph)?)?;
    }
    Ok(())
}

/// Compile the image's sources: the Node loader's empty entry plus its graph units, or a core
/// image's whole source as the entry itself.
pub(super) fn compile_sources(
    core: bool,
    graph: &DependencyGraph,
    entry: &Path,
    manifest: SourceManifest,
) -> Result<CompiledSources, String> {
    if !core {
        return manifest.compile();
    }
    let file = graph
        .files
        .get(entry)
        .ok_or("core entry is not in the module graph")?;
    let source = crate::host::shared_vm::commonjs::source_text(&file.bytes);
    manifest.compile_closed(&source, file.kind)
}

/// Stage the host services, saved runs and bootstrap an image links: a core image links none,
/// a Node image takes the operation table its program can reach and a snapshot of the builtins
/// it names. Returns the image inputs, the operations an image that starts from a saved heap
/// keeps, and its saved runs (`dump_saved_waits`). A `strict` image whose entry reads a process
/// input runs it from the startup snapshot alone (`RESTORED`).  // AUDIT(TOD-2543 #71e) open work order (do it, then delete this comment; never delete it unfixed): take an ImageMode enum instead of the core and strict bools.
pub(super) fn stage_image(
    core: bool,
    strict: bool,
    graph: &DependencyGraph,
    work: &Path,
    native_entry: &Path,
    inputs: NativeImageInputs,
    waits: &[super::strict::Answers],
    report: &mut Value,
) -> Result<(NativeImageInputs, Option<BitSet>, Vec<SavedWait>), String> {
    if core {
        return Ok(core_stage(inputs, report));
    }
    // A program whose build-time runs wait for input before reading any resumes the run whose
    // answers hold as it starts: no entry run and no installation, so no startup snapshot.
    let saved = prepare_saved_waits(waits, work, native_entry, report);
    let (inputs, startup_held) = if saved.is_empty() {
        bootstrap_inputs(graph, work, native_entry, inputs, report)?
    } else {
        (inputs, None)
    };
    // A strict image whose entry reads a process input runs it from the startup snapshot alone.
    let restored = strict && startup_held.is_some();
    // The heaps the image starts from: each saved run's, else the startup snapshot's.
    let heaps = start_heaps(startup_held, &saved);
    let lane_opcodes = saved_lane_opcodes(&saved, &heaps);
    append_image_flags(&inputs, &saved, lane_opcodes.as_deref(), restored, graph)?;
    // An image that starts from a saved heap (a saved run's, or the startup snapshot's) starts
    // from the operations that heap holds, and the builders of the builtins its program may
    // name only as it runs (`require`, a lazy global's module): every one the graph names.
    let held = (!heaps.is_empty()).then(|| kept_operations(&heaps, graph, report));
    Ok((inputs, held, saved))
}

/// The lane rows an image with saved runs installs: the opcodes each saved heap recorded where it
/// was saved (`prefix::HeldOperations`), sorted and distinct; none for an image without saved runs.
fn saved_lane_opcodes(
    saved: &[SavedWait],
    heaps: &[super::prefix::HeldOperations],
) -> Option<Vec<u16>> {
    (!saved.is_empty()).then(|| {
        let mut opcodes: Vec<u16> = heaps
            .iter()
            .flat_map(|heap| heap.2.iter().copied())
            .collect();
        opcodes.sort_unstable();
        opcodes.dedup();
        opcodes
    })
}

/// Appends the image's build flags to its catalog: whether it makes code, runs WebAssembly,
/// resumes at rest, restores its startup snapshot and reaches `Intl`.
fn append_image_flags(
    inputs: &NativeImageInputs,
    saved: &[SavedWait],
    lane_opcodes: Option<&[u16]>,
    restored: bool,
    graph: &DependencyGraph,
) -> Result<(), String> {
    fs::OpenOptions::new().append(true).open(inputs.catalog())
        .and_then(|mut catalog| catalog.write_all(format!("{}const MAKES_CODE: bool = {};\nconst RUNS_WASM: bool = {};\nconst RESTORED: bool = {restored};\nconst REACHES_INTL: bool = {};\n",
            resumes_at_rest(saved, lane_opcodes), makes_code(graph), runs_wasm(graph), reaches_intl(graph)).as_bytes()))
        .map_err(|error| error.to_string())
}

/// The host operations the image keeps: those of the saved heaps, the builders of the builtins its
/// program names as it runs, and the bindings it may load as it runs.
fn kept_operations(
    heaps: &[super::prefix::HeldOperations],
    graph: &DependencyGraph,
    report: &mut Value,
) -> BitSet {
    // What the global object holds only for globals no loaded code names (a pending lazy
    // global's initializer, an accessor's getter) runs only when code reads one of those
    // names: code the program holds names it, code it loads may, and so may a computed read
    // of the global object, which code reaches by an alias's name or a sloppy call's `this`.
    let names_any = reads_any_global(graph);
    // A compression stream builds `zlib` by name (`commonjs::zlib_module_named`): kept where
    // the program can reach the class, by its global or `stream/web`.
    let compresses = names_any || compresses_streams(graph);
    // A group is read where the program names one of its globals, or where host code reads
    // one by name as it runs (`shared_vm::HOST_READ_GLOBALS`).
    let kept = |names: &Vec<String>| {
        names_any
            || names.iter().any(|name| {
                graph.global_names.contains(name)
                    || crate::host::shared_vm::HOST_READ_GLOBALS.contains(&name.as_str())
            })
    };
    record_unnamed_globals(report, heaps, &kept);
    let lazy = heaps
        .iter()
        .flat_map(|heap| &heap.1)
        .filter(|(names, _)| kept(names))
        .flat_map(|(_, operations)| operations.iter().copied());
    super::host_operations::kept_set(
        heaps
            .iter()
            .flat_map(|heap| heap.0.iter().copied())
            .chain(lazy)
            .chain(builtin_builders(graph, names_any, compresses))
            .chain(bound_operations(graph)),
    )
}

/// The operations of the builtins the program may name as it runs, by name.
fn builtin_builders(
    graph: &DependencyGraph,
    names_any: bool,
    compresses: bool,
) -> impl Iterator<Item = u32> + '_ {
    graph
        .snapshot_builtins()
        .into_iter()
        .chain(crate::modules::util_lazy_shared_vm::lazy_global_modules().map(str::to_owned))
        .chain(compresses.then(|| "zlib".to_owned()))
        .chain(
            crate::host::shared_vm::commonjs::replaceable_lazy_global_modules()
                .filter(move |(name, _)| {
                    names_any
                        || graph.global_names.contains(*name)
                        || crate::host::shared_vm::HOST_READ_GLOBALS.contains(name)
                })
                .map(|(_, module)| module.to_owned()),
        )
        .filter_map(|name| crate::host::shared_vm::commonjs::builtin_operation_of(&name))
        .map(|operation| operation.0)
}

/// The `unnamed_globals` report: each held group's names, operation count and whether it is kept.
fn record_unnamed_globals(
    report: &mut Value,
    heaps: &[super::prefix::HeldOperations],
    kept: &dyn Fn(&Vec<String>) -> bool,
) {
    report["unnamed_globals"] = json!(
        heaps
            .iter()
            .flat_map(|heap| &heap.1)
            .map(|(names, operations)| json!({
                "names": names, "operations": operations.len(), "kept": kept(names),
            }))
            .collect::<Vec<_>>()
    );
}

/// The worker: runs the native entry's residual `program` with the build-time gate armed
/// (`aot::prefix`), under `assumptions` (`QUESTION=0|1`), to its first wait for input, and writes
/// the run saved there to `output` and the writes it made before to `output` with the extension
/// `effects` (JSON pairs of descriptor and bytes). Fails when the run does not reach such a wait,
/// having read a dynamic input.
pub(super) fn build_rest(
    program: &Path,
    output: &Path,
    assumptions: &[String],
) -> Result<(), String> {
    if !crate::host::startup_snapshot::native_bootstrap_environment_is_neutral() {
        return Err("native wait worker received process-specific configuration".into());
    }
    let program = quench_runtime::ResidualProgram::read_binary(program)?;
    super::prefix::begin(super::strict::parse_assumptions(assumptions)?);
    let host = crate::NodeHost::new(vec!["quench".into()]).with_exec_argv(Vec::new())?;
    let mut runtime = crate::shared_run::EntryRuntime::new(
        quench_runtime::Runtime::new(host),
        crate::shared_run::Teardown::Free,
    );
    let execution = runtime.execute_deferred_jobs(&program);
    let completion = crate::shared_run::finish_shared_execution(&mut runtime, &program, execution);
    finish_wait_gate(output, completion)
}

/// Writes the wait the build-time run reached, or says why that run could not be saved there.
fn finish_wait_gate(
    output: &Path,
    completion: Result<crate::shared_run::SharedCompletion, String>,
) -> Result<(), String> {
    match super::prefix::finish() {
        super::prefix::Residual::Waiting(effects, Ok(rest), held, _) => {
            write_wait_files(output, rest, &held, &effects)
        }
        super::prefix::Residual::Waiting(_, Err(why), ..) => Err(format!(
            "a wait for input whose state cannot be saved ({why})"
        )),
        super::prefix::Residual::Dynamic(input) => Err(format!(
            "the native entry's build-time run read {input} before its first wait"
        )),
        super::prefix::Residual::Question(question) => Err(format!(
            "the native entry's build-time run asked {} before its first wait",
            question.key()
        )),
        super::prefix::Residual::Effects(_) => Err(format!(
            "the native entry's build-time run did not wait for input ({:?})",
            completion.err()
        )),
    }
}

/// Writes a wait's saved rest to `output`, and beside it its held operations and its effects.
fn write_wait_files(
    output: &Path,
    rest: impl AsRef<[u8]>,
    held: &impl serde::Serialize,
    effects: &impl serde::Serialize,
) -> Result<(), String> {
    fs::write(output, rest).map_err(|error| error.to_string())?;
    fs::write(
        output.with_extension("operations"),
        serde_json::to_vec(held).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    fs::write(
        output.with_extension("effects"),
        serde_json::to_vec(effects).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

/// A run saved at its first wait for input: the answers it assumed, the writes it made before
/// the wait, and the saved runtime's file.
pub(super) struct SavedWait {
    answers: super::strict::Answers,
    effects: Vec<(i32, Vec<u8>)>,
    rest: PathBuf,
    /// The host operations the saved runtime holds.
    held: super::prefix::HeldOperations,
}

/// Saves, per answer set of `runs`, the native entry's run at its first wait (`--wait-worker`);
/// none when any run cannot be saved, which `report` names.
fn prepare_saved_waits(
    runs: &[super::strict::Answers],
    work: &Path,
    native_entry: &Path,
    report: &mut Value,
) -> Vec<SavedWait> {
    let mut saved = Vec::new();
    for (index, answers) in runs.iter().enumerate() {
        let rest = work.join(format!("rest-{index}.bin"));
        match run_wait_worker(native_entry, &rest, answers) {
            Ok((effects, held)) => saved.push(SavedWait {
                answers: answers.clone(),
                effects,
                rest,
                held,
            }),
            Err(error) => {
                report["resume"] = json!({"status": "unavailable", "diagnostic": error});
                return Vec::new();
            }
        }
    }
    if !saved.is_empty() {
        report["resume"] = json!({"status": "prepared", "runs": saved.iter().map(|wait| json!({
            "answers": wait.answers.iter().map(|(question, answer)| (question.key(), *answer)).collect::<Vec<_>>(),
            "writes": wait.effects.len(), "bytes": fs::metadata(&wait.rest).map_or(0, |metadata| metadata.len()),
        })).collect::<Vec<_>>()});
    }
    saved
}

/// Runs the native entry's `--wait-worker` to its first wait under `answers`, saving its rest to
/// `rest`, and reads back the effects and held operations it wrote.
fn run_wait_worker(
    native_entry: &Path,
    rest: &Path,
    answers: &super::strict::Answers,
) -> Result<(Vec<(i32, Vec<u8>)>, super::prefix::HeldOperations), String> {
    let compiler = crate::shared_run::current_executable().map_err(|error| error.to_string())?;
    let mut worker = Command::new(compiler);
    worker
        .args(["compile", WAIT_WORKER_OPTION])
        .arg(native_entry)
        .arg(rest)
        .args(
            answers
                .iter()
                .map(|(question, answer)| format!("{}={}", question.key(), u8::from(*answer))),
        );
    crate::host::startup_snapshot::neutralize_native_bootstrap_environment(&mut worker);
    quench_runtime::native_link::checked_output(&mut worker, "native wait preparation")?;
    let read = |extension: &str| {
        fs::read(rest.with_extension(extension)).map_err(|error| error.to_string())
    };
    let effects = serde_json::from_slice(&read("effects")?).map_err(|error| error.to_string())?;
    let held = serde_json::from_slice(&read("operations")?).map_err(|error| error.to_string())?;
    Ok((effects, held))
}

/// The catalog's `RESUMES_AT_REST` (`image_driver`): each saved run, which an image whose
/// answers hold as it starts resumes.
fn resumes_at_rest(saved: &[SavedWait], lane_opcodes: Option<&[u16]>) -> String {
    let runs = saved.iter().map(|wait| {
        let answers = wait.answers.iter().map(|(question, answer)| format!("({:?}, {answer})", question.key())).collect::<Vec<_>>().join(", ");
        let writes = wait.effects.iter().map(|(descriptor, bytes)| format!("({descriptor}, &{bytes:?})")).collect::<Vec<_>>().join(", ");
        format!("quench::aot::SavedWait {{ answers: &[{answers}], effects: &[{writes}], rest: include_bytes!({:?}) }}", wait.rest.display().to_string())
    }).collect::<Vec<_>>().join(", ");
    // The runs answer every yes-or-no input the build-time evaluation asked, each both ways
    // (`strict::specialize`), so one always holds: an image with saved runs links no other start.
    // An image that only resumes them installs lane handlers for `lane_opcodes`, those its
    // heaps' programs hold, any other running on the general path; one that runs its entry,
    // every one.
    let group = crate::LANE_ROW_GROUP;
    let lanes = match lane_opcodes {
        Some(opcodes) => {
            let rows = opcodes
                .iter()
                .map(|op| format!("&quench::lane_rows::g{}::R{}", op / group, op % group))
                .collect::<Vec<_>>()
                .join(", ");
            format!("quench::install_lane_rows(&[{rows}])")
        }
        None => "quench::install_all_lane_rows()".to_owned(),
    };
    format!(
        "static RESUMES_AT_REST: &[quench::aot::SavedWait] = &[{runs}];\nconst RESUME_ONLY: bool = {};\nfn install_lanes() {{ {lanes} }}\n",
        !saved.is_empty()
    )
}

/// Link the staged image with the driver of its host: the Node host's loader image, or the
/// runtime's own host for a core image.  // AUDIT(TOD-2543 #71e) open work order (do it, then delete this comment; never delete it unfixed): take the ImageMode enum instead of the core bool.
pub(super) fn link_image(
    core: bool,
    support: &NativeSupport,
    inputs: &NativeImageInputs,
    work: &Path,
    staged: &Path,
    graph: &DependencyGraph,
    held: Option<BitSet>,
    report: &mut Value,
) -> Result<NativeLinkAudit, String> {
    let driver = work.join("driver.rs");
    let source = if core {
        include_str!("image_driver_core.rs")
    } else {
        include_str!("image_driver.rs")
    };
    fs::write(&driver, source).map_err(|error| error.to_string())?;
    if core {
        return support.link_audited_core(inputs, &driver, staged);
    }
    super::host_operations::link_with_reached_operations(
        support, inputs, &driver, staged, graph, held, report,
    )
}

/// The image's recorded dynamic dependencies (`otool -L`/`readelf -d`), for the report.
pub(super) fn native_dependencies(executable: &Path) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    let output = quench_runtime::native_link::checked_output(
        Command::new("otool").arg("-L").arg(executable),
        "native dependency audit",
    )?;
    #[cfg(target_os = "linux")]
    let output = quench_runtime::native_link::checked_output(
        Command::new("readelf").arg("-d").arg(executable),
        "native dependency audit",
    )?;
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = executable;
        return Err("native image dependency auditing supports macOS and Linux".into());
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    String::from_utf8(output).map_err(|error| error.to_string())
}
