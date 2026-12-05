//! Matched declared-variant process measurements. Timing and sampled tree
//! memory are separate experiments; neither rewrites guest/harness inputs.
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};
#[path = "run-aot-stages/measurement.rs"]
mod measurement;
const TIMEOUT: Duration = Duration::from_secs(30);

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// The validated inputs of one comparison.
struct Inputs {
    suite: PathBuf,
    node: PathBuf,
    oracle: PathBuf,
    stage_path: PathBuf,
    jit_report: PathBuf,
    stage: Value,
    jit: Value,
    rounds: usize,
}

/// What every variant measurement of one comparison shares.
struct Harness<'a> {
    inputs: &'a Inputs,
    output: &'a Path,
    pinned_jit: &'a Path,
}

fn run() -> Result<(), String> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let [suite, stage, jit_report, node, oracle, output, rounds] = args.as_slice() else {
        return Err("usage: compare-aot-stage SUITE STAGE_REPORT JIT_CARGO_REPORT NODE NODE_ORACLE OUTPUT ROUNDS".into());
    };
    let inputs = load_inputs(suite, stage, jit_report, node, oracle, rounds)?;
    let output = create_output(output)?;
    let pinned_jit = output.join("quench-jit");
    let executable = inputs.jit["executable"]
        .as_str()
        .ok_or("JIT executable path missing")?;
    fs::copy(executable, &pinned_jit).map_err(|e| e.to_string())?;
    let records = inputs.stage["records"]
        .as_array()
        .ok_or("AOT stage variant records missing")?;
    let harness = Harness {
        inputs: &inputs,
        output: &output,
        pinned_jit: &pinned_jit,
    };
    let mut results = Vec::new();
    for (index, record) in records.iter().enumerate() {
        results.push(measure_record(&harness, index, records.len(), record)?);
    }
    let passed = results.iter().all(|row| row["passed"] == true)
        && results.len() == records.len()
        && !results.is_empty();
    let report = comparison_report(&inputs, records, passed, results);
    fs::write(
        output.join("report.json"),
        serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    if passed {
        Ok(())
    } else {
        Err("matched comparison failed correctness or memory observation".into())
    }
}

/// Parse and check the arguments, then load the stage report and the JIT build artifact.
fn load_inputs(
    suite: &str,
    stage: &str,
    jit_report: &str,
    node: &str,
    oracle: &str,
    rounds: &str,
) -> Result<Inputs, String> {
    let rounds: usize = rounds.parse().map_err(|_| "invalid rounds")?;
    if rounds == 0 {
        return Err("rounds must be positive".into());
    }
    let canonical = |path: &str| fs::canonicalize(path).map_err(|e| e.to_string());
    let suite = canonical(suite)?;
    let node = canonical(node)?;
    let oracle = canonical(oracle)?;
    let stage_path = canonical(stage)?;
    let jit_report = canonical(jit_report)?;
    let stage = load_stage(&stage_path)?;
    let jit = jit_artifact(&jit_report)?;
    Ok(Inputs {
        suite,
        node,
        oracle,
        stage_path,
        jit_report,
        stage,
        jit,
        rounds,
    })
}

/// The stage report, once its correctness gate has passed.
fn load_stage(stage_path: &Path) -> Result<Value, String> {
    let stage: Value = serde_json::from_slice(&fs::read(stage_path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if stage["failed"] != 0 {
        return Err("AOT stage correctness gate has not passed".into());
    }
    Ok(stage)
}

/// The one optimized test-profile executable artifact of the JIT build.
fn jit_artifact(jit_report: &Path) -> Result<Value, String> {
    let artifacts = fs::read_to_string(jit_report)
        .map_err(|e| e.to_string())?
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    if !artifacts
        .iter()
        .any(|row| row["reason"] == "build-finished" && row["success"] == true)
    {
        return Err("JIT build did not finish successfully".into());
    }
    let mut jit = artifacts
        .into_iter()
        .filter(|row| {
            row["reason"] == "compiler-artifact"
                && row["target"]["name"] == "run-test"
                && row["profile"]["test"] == false
        })
        .collect::<Vec<_>>();
    if jit.len() != 1 {
        return Err("JIT executable artifact is ambiguous or missing".into());
    }
    Ok(jit.remove(0))
}

/// The output directory, created fresh and canonicalized.
fn create_output(output: &str) -> Result<PathBuf, String> {
    fs::create_dir(output).map_err(|e| e.to_string())?;
    fs::canonicalize(output).map_err(|e| e.to_string())
}

/// One variant's result row: a compiler-negative case has no executable to time.
fn measure_record(
    harness: &Harness<'_>,
    index: usize,
    total: usize,
    record: &Value,
) -> Result<Value, String> {
    let relative = record["path"].as_str().ok_or("test path missing")?;
    let variant = record["variant"].as_str().ok_or("variant missing")?;
    if record["compiler_negative"].is_object() {
        return Ok(
            json!({"path":relative,"variant":variant,"passed":record["outcome"]=="pass",
            "compiler_negative":record["compiler_negative"],"runtime_comparison":"not-applicable: expected compiler rejection has no executable"}),
        );
    }
    let aot = record["link_report"]["binary"]
        .as_str()
        .ok_or("AOT executable missing")?;
    let engines = engine_commands(harness, relative, variant, aot);
    let directory = harness.output.join(index.to_string());
    fs::create_dir(&directory).map_err(|e| e.to_string())?;
    let (setup, timing, memory) =
        observe_engines(&engines, index, harness.inputs.rounds, &directory)?;
    let passed = variant_passed(&setup, &timing, &memory);
    let result = json!({"path":relative,"variant":variant,"passed":passed,"setup":setup,"timing":timing,"memory":memory});
    fs::write(
        directory.join("record.json"),
        serde_json::to_vec_pretty(&result).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    println!(
        "variant={}/{} {} {} passed={}",
        index + 1,
        total,
        relative,
        variant,
        passed
    );
    Ok(result)
}

/// The command each engine runs for one declared variant of one test.
fn engine_commands(
    harness: &Harness<'_>,
    relative: &str,
    variant: &str,
    aot: &str,
) -> [(&'static str, Vec<String>); 3] {
    let inputs = harness.inputs;
    let config = vec![
        format!("TEST262_DIR={}", inputs.suite.display()),
        format!("TEST262_TEST_TIMEOUT_MS={}", TIMEOUT.as_millis()),
    ];
    let path = inputs.suite.join("test").join(relative);
    let mut aot_command = config.clone();
    aot_command.push(aot.into());
    let mut jit_command = config.clone();
    jit_command.extend([
        harness.pinned_jit.to_string_lossy().into_owned(),
        "--variant".into(),
        variant.into(),
        path.to_string_lossy().into_owned(),
    ]);
    let mut node_command = config;
    node_command.extend([
        inputs.node.to_string_lossy().into_owned(),
        "--experimental-vm-modules".into(),
        inputs.oracle.to_string_lossy().into_owned(),
        relative.into(),
        variant.into(),
    ]);
    [
        ("aot", aot_command),
        ("jit", jit_command),
        ("node", node_command),
    ]
}

/// The setup, timing and memory observations of every engine for one case.
fn observe_engines(
    engines: &[(&str, Vec<String>)],
    index: usize,
    rounds: usize,
    directory: &Path,
) -> Result<(Vec<Value>, Vec<Value>, Vec<Value>), String> {
    let env_program = Path::new("/usr/bin/env");
    let mut setup = Vec::new();
    for (engine, command) in engines {
        setup.push(json!({"engine":engine,"observation":measurement::run(env_program,command,directory,&format!("setup-{engine}"),TIMEOUT,true)?}));
    }
    let mut timing = Vec::new();
    for round in 0..rounds {
        for position in 0..engines.len() {
            let (engine, command) = &engines[(index + round + position) % engines.len()];
            timing.push(json!({"round":round,"position":position,"engine":engine,"observation":measurement::run(env_program,command,directory,&format!("timing-{round}-{engine}"),TIMEOUT,true)?}));
        }
    }
    let mut memory = Vec::new();
    for (engine, command) in engines {
        memory.push(json!({"engine":engine,"observation":measurement::run_with_tree(env_program,command,directory,&format!("memory-{engine}"),TIMEOUT,true)?}));
    }
    Ok((setup, timing, memory))
}

/// A variant passes when every observation succeeded and every memory sample saw the process tree.
fn variant_passed(setup: &[Value], timing: &[Value], memory: &[Value]) -> bool {
    setup
        .iter()
        .chain(timing)
        .chain(memory)
        .all(|row| row["observation"]["success"] == true)
        && memory.iter().all(|row| {
            row["observation"]["sampled_process_tree"]["observed_samples"]
                .as_u64()
                .is_some_and(|samples| samples > 0)
        })
}

/// Whether the JIT artifact and every compiled case were built at the production optimization level.
fn production_optimization(jit: &Value, records: &[Value]) -> bool {
    jit["profile"]["opt_level"] == "3"
        && records
            .iter()
            .filter(|row| !row["compiler_negative"].is_object())
            .all(|row| row["link_report"]["support_artifacts"]["optimization_level"] == "3")
}

fn comparison_report(
    inputs: &Inputs,
    records: &[Value],
    passed: bool,
    results: Vec<Value>,
) -> Value {
    json!({"schema":1,"passed":passed,"stage_report":inputs.stage_path,"jit_cargo_report":inputs.jit_report,"jit_artifact":inputs.jit,"node":inputs.node,"oracle":inputs.oracle,"rounds":inputs.rounds,"production_optimization":production_optimization(&inputs.jit, records),"records":results,
        "scope":"Same declared variants through AOT/shared JIT/Node, rotating engine order. Fresh-process startup-inclusive timing; premeasurement setup separate. Memory observation separate from timing, sampled resident sum is a lower bound. No steady-state throughput claim; production optimization is a prerequisite, not sufficient performance qualification."})
}
