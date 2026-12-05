//! Separately linked Test262 qualification, preserving the existing stage and
//! metadata authorities. Durable variant records precede aggregate summaries.
use quench_test262::{ResolvedStage, TestMetadata, TestVariant, discover_js_files, resolve_stages};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};
#[path = "run-aot-stages/measurement.rs"]
mod measurement;

const COMPILE_TIMEOUT: Duration = Duration::from_secs(300);
const EXECUTE_TIMEOUT: Duration = Duration::from_secs(30);
const REPORT_SCHEMA: u32 = 3;
const NATIVE_OBJECT_EXTENSION: &str = "o";

/// The inputs shared by every stage of one qualification run.
struct Run {
    root: PathBuf,
    emitter: PathBuf,
    sdk: PathBuf,
    output: PathBuf,
    rounds: usize,
    dynamic: bool,
}

/// One stage's directory and the position of its files within the run.
struct StageRun<'a> {
    run: &'a Run,
    stage: &'a ResolvedStage,
    root: PathBuf,
    total: usize,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let (run, from, to) = parse_arguments(&args)?;
    let stages = resolve_stages(&run.root)?;
    let selected = stages
        .iter()
        .filter(|stage| stage.id >= from && stage.id <= to)
        .collect::<Vec<_>>();
    if selected.is_empty() {
        return Err("stage range contains no stages".into());
    }
    let mut summaries = Vec::new();
    for stage in selected {
        let summary = run_stage(&run, stage, &stages)?;
        summaries.push(json!({"stage":stage.id,"files":summary["files"],"variants":summary["variants"],"passed":summary["passed"],"failed":summary["failed"]}));
        fs::write(
            run.output.join("stages.json"),
            serde_json::to_vec_pretty(&summaries).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        if summary["files"] == 0 || summary["failed"] != 0 {
            return Err(format!(
                "stage {} did not pass its linked AOT correctness gate",
                stage.id
            ));
        }
    }
    Ok(())
}

/// The run's inputs (canonicalized, with the output directory created) and its stage range.
fn parse_arguments(args: &[String]) -> Result<(Run, u32, u32), String> {
    let [root, emitter, sdk, output, from, to, rounds, trailing @ ..] = args else {
        return Err("usage: run-aot-stages ROOT EMITTER SDK_REPORT OUTPUT FROM TO ROUNDS [--dynamic-source]".into());
    };
    let dynamic = match trailing {
        [] => false,
        [flag] if flag == "--dynamic-source" => true,
        _ => return Err("unknown AOT stage option".into()),
    };
    let from: u32 = from.parse().map_err(|_| "invalid first stage")?;
    let to: u32 = to.parse().map_err(|_| "invalid last stage")?;
    let rounds: usize = rounds.parse().map_err(|_| "invalid measurement rounds")?;
    if from > to || rounds == 0 {
        return Err("stage range and measurement rounds must be nonempty".into());
    }
    let canonical = |path: &str| fs::canonicalize(path).map_err(|e| e.to_string());
    let root = canonical(root)?;
    let emitter = canonical(emitter)?;
    let sdk = canonical(sdk)?;
    let output = PathBuf::from(output);
    fs::create_dir(&output).map_err(|e| e.to_string())?;
    let output = fs::canonicalize(output).map_err(|e| e.to_string())?;
    let run = Run {
        root,
        emitter,
        sdk,
        output,
        rounds,
        dynamic,
    };
    Ok((run, from, to))
}

/// Qualify every file a stage owns, writing its plan and report; returns the stage summary.
fn run_stage(run: &Run, stage: &ResolvedStage, stages: &[ResolvedStage]) -> Result<Value, String> {
    let files = discover_js_files(&stage.root)?
        .into_iter()
        .filter(|file| stage.owns_file(file, stages))
        .collect::<Vec<_>>();
    let stage_root = run.output.join(format!("stage-{}", stage.id));
    fs::create_dir(&stage_root).map_err(|e| e.to_string())?;
    let files = files
        .into_iter()
        .map(|path| {
            let original = fs::read_to_string(&path).map_err(|e| e.to_string())?;
            Ok((path, TestMetadata::parse(&original)?))
        })
        .collect::<Result<Vec<_>, String>>()?;
    write_plan(&stage_root, &files)?;
    let stage_run = StageRun {
        run,
        stage,
        root: stage_root,
        total: files.len(),
    };
    let mut records = Vec::new();
    for (index, (path, metadata)) in files.iter().enumerate() {
        for variant in metadata.variants() {
            records.push(run_variant(&stage_run, index, path, metadata, variant)?);
        }
    }
    let summary = stage_summary(run, stage, files.len(), &records);
    fs::write(
        stage_run.root.join("report.json"),
        serde_json::to_vec_pretty(&summary).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(summary)
}

fn write_plan(stage_root: &Path, files: &[(PathBuf, TestMetadata)]) -> Result<(), String> {
    let plan = files.iter().map(|(path,metadata)| json!({"path":path,"variants":metadata.variants().iter().map(|variant|variant.name()).collect::<Vec<_>>()})).collect::<Vec<_>>();
    fs::write(
        stage_root.join("plan.json"),
        serde_json::to_vec_pretty(&plan).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn stage_summary(run: &Run, stage: &ResolvedStage, files: usize, records: &[Value]) -> Value {
    let passed = records.iter().filter(|r| r["outcome"] == "pass").count();
    let compiler_negatives = records
        .iter()
        .filter(|r| r["compiler_negative"].is_object() && r["outcome"] == "pass")
        .count();
    json!({"schema":REPORT_SCHEMA,"stage":stage.id,"path":stage.path,"files":files,"variants":records.len(),"passed":passed,"failed":records.len()-passed,
        "rounds":run.rounds,"dynamic_source":run.dynamic,"emitter":run.emitter,"sdk_report":run.sdk,"records":records,
        "compiler_negative_variants":compiler_negatives,
        "scope":"Linked variants execute; typed expected compiler negatives require no image and have no runtime observations. Timing includes startup and OS time but excludes tree sampling. Separate memory observation reports a sampled process-tree resident sum, a lower bound. No matched JIT/Node performance claim. Unmatched compiler failures remain failures."})
}

/// One variant of one file: compile it, observe the linked binary, and write its record.
fn run_variant(
    stage_run: &StageRun<'_>,
    index: usize,
    path: &Path,
    metadata: &TestMetadata,
    variant: TestVariant,
) -> Result<Value, String> {
    let case_root = stage_run.root.join(format!("{index}-{}", variant.name()));
    fs::create_dir(&case_root).map_err(|e| e.to_string())?;
    let evidence = measure_variant(stage_run.run, path, metadata, variant, &case_root)?;
    let test_root = stage_run.run.root.join("test");
    let record = variant_record(
        stage_run.stage,
        path,
        &test_root,
        metadata,
        variant,
        &evidence,
    )?;
    fs::write(
        case_root.join("record.json"),
        serde_json::to_vec_pretty(&record).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    println!(
        "stage={} file={}/{} variant={} outcome={}",
        stage_run.stage.id,
        index + 1,
        stage_run.total,
        variant.name(),
        if evidence.passed { "pass" } else { "fail" }
    );
    Ok(record)
}

/// What one variant's compilation and its binary's runs left behind, and whether it passed.
struct Evidence {
    image_root: PathBuf,
    binary: PathBuf,
    compilation: Value,
    compiler_negative: Option<Value>,
    observations: Vec<Value>,
    memory: Option<Value>,
    passed: bool,
}

/// Compile one variant and observe its binary.
fn measure_variant(
    run: &Run,
    path: &Path,
    metadata: &TestMetadata,
    variant: TestVariant,
    case_root: &Path,
) -> Result<Evidence, String> {
    let image_root = case_root.join("image");
    let compilation = compile_case(run, path, variant, case_root, &image_root)?;
    let compiled = compilation["success"] == true;
    let binary = image_root.join("native-test");
    let compiler_negative = compiler_negative_report(&image_root)?;
    let negative_valid = compiler_negative
        .as_ref()
        .is_some_and(|proof| negative_proof_holds(proof, metadata, variant, &image_root, &binary));
    let linked = compiled && compiler_negative.is_none() && binary.is_file();
    let (observations, memory) = observe_binary(run, &binary, case_root, linked)?;
    let passed = variant_passed(
        &compilation,
        compiled,
        linked,
        negative_valid,
        &observations,
        memory.as_ref(),
        run.rounds,
    );
    Ok(Evidence {
        image_root,
        binary,
        compilation,
        compiler_negative,
        observations,
        memory,
        passed,
    })
}

/// The durable record of one variant: its evidence, its verdict and the image it produced.
fn variant_record(
    stage: &ResolvedStage,
    path: &Path,
    test_root: &Path,
    metadata: &TestMetadata,
    variant: TestVariant,
    evidence: &Evidence,
) -> Result<Value, String> {
    Ok(
        json!({"path":path.strip_prefix(test_root).map_err(|e| e.to_string())?,"stage":stage.id,"variant":variant.name(),
        "negative_phase":metadata.negative_phase,"negative_type":metadata.negative_type,"compilation":evidence.compilation,"observations":evidence.observations,
        "memory_observation":evidence.memory,
        "compiler_negative":evidence.compiler_negative,
        "binary_bytes":fs::metadata(&evidence.binary).ok().map(|m|m.len()),"outcome":if evidence.passed {"pass"} else {"fail"},
        "link_report":fs::read_to_string(evidence.image_root.join("link-report.json")).ok().and_then(|s|serde_json::from_str::<Value>(&s).ok())}),
    )
}

/// Run the emitter on one variant, with its image written under `image_root`.
fn compile_case(
    run: &Run,
    path: &Path,
    variant: TestVariant,
    case_root: &Path,
    image_root: &Path,
) -> Result<Value, String> {
    let mut arguments = vec![
        path.to_string_lossy().into_owned(),
        image_root.to_string_lossy().into_owned(),
        variant.name().into(),
        run.root.join("harness").to_string_lossy().into_owned(),
        "--sdk-report".into(),
        run.sdk.to_string_lossy().into_owned(),
        "--engine-fallback".into(),
    ];
    if run.dynamic {
        arguments.push("--dynamic-source".into());
    }
    measurement::run(
        &run.emitter,
        &arguments,
        case_root,
        "compile",
        COMPILE_TIMEOUT,
        false,
    )
}

fn compiler_negative_report(image_root: &Path) -> Result<Option<Value>, String> {
    fs::read_to_string(image_root.join(quench_test262::NATIVE_COMPILE_REPORT_FILENAME))
        .ok()
        .map(|source| serde_json::from_str::<Value>(&source).map_err(|e| e.to_string()))
        .transpose()
}

/// Whether the image directory holds no native object, so a rejected case produced none.
fn holds_no_native_objects(image_root: &Path) -> bool {
    fs::read_dir(image_root).ok().is_some_and(|mut entries| {
        entries.all(|entry| {
            entry.is_ok_and(|entry| {
                entry.path().extension().and_then(|ext| ext.to_str())
                    != Some(NATIVE_OBJECT_EXTENSION)
            })
        })
    })
}

/// Whether the compiler's typed rejection is the expected negative, with no image produced.
fn negative_proof_holds(
    proof: &Value,
    metadata: &TestMetadata,
    variant: TestVariant,
    image_root: &Path,
    binary: &Path,
) -> bool {
    proof_names_expectation(proof, metadata, variant)
        && holds_no_native_objects(image_root)
        && !binary.exists()
        && expected_site_holds(proof, metadata)
}

/// Whether the proof reports the expected outcome, schema, variant, phase and type, with no objects.
fn proof_names_expectation(proof: &Value, metadata: &TestMetadata, variant: TestVariant) -> bool {
    proof["outcome"] == quench_test262::EXPECTED_COMPILER_NEGATIVE
        && proof["schema_version"] == quench_test262::NATIVE_COMPILE_REPORT_SCHEMA
        && proof["variant"] == variant.name()
        && proof["expected_phase"].as_str() == metadata.negative_phase.as_deref()
        && metadata.negative_type.as_deref() == Some("SyntaxError")
        && proof["expected_type"] == "SyntaxError"
        && proof["observed_type"] == "SyntaxError"
        && proof["native_objects"] == 0
}

/// The entry or dependency site a rejection of the expected phase must be reported at.
fn expected_site_holds(proof: &Value, metadata: &TestMetadata) -> bool {
    match metadata.negative_phase.as_deref() {
        Some("parse" | "early") => proof["observed_site"] == "Entry",
        Some("resolution") => proof["observed_site"] == "Dependency",
        _ => false,
    }
}

/// Time the linked binary once per round and sample its memory; an unlinked variant runs nothing.
fn observe_binary(
    run: &Run,
    binary: &Path,
    case_root: &Path,
    linked: bool,
) -> Result<(Vec<Value>, Option<Value>), String> {
    if !linked {
        return Ok((Vec::new(), None));
    }
    let mut observations = Vec::new();
    for round in 0..run.rounds {
        observations.push(measurement::run(
            binary,
            &[],
            case_root,
            &format!("run-{round}"),
            EXECUTE_TIMEOUT,
            true,
        )?);
    }
    let memory =
        measurement::run_with_tree(binary, &[], case_root, "memory", EXECUTE_TIMEOUT, true)?;
    Ok((observations, Some(memory)))
}

/// A variant passes when its compilation succeeded and either its expected negative is proven or its
/// linked binary ran every round successfully and its memory was sampled.
fn variant_passed(
    compilation: &Value,
    compiled: bool,
    linked: bool,
    negative_valid: bool,
    observations: &[Value],
    memory: Option<&Value>,
    rounds: usize,
) -> bool {
    let memory_valid = memory.is_some_and(|record| {
        record["success"] == true
            && record["sampled_process_tree"]["observed_samples"]
                .as_u64()
                .is_some_and(|samples| samples > 0)
    });
    compiled
        && !compilation["maximum_resident_bytes"].is_null()
        && (negative_valid
            || (linked
                && observations.len() == rounds
                && memory_valid
                && observations
                    .iter()
                    .all(|run| run["success"] == true && !run["maximum_resident_bytes"].is_null())))
}
