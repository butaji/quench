//! Native admission and original scenario observations for the pinned npm corpus.
#[path = "run-npm-aot/options.rs"]
mod options;
#[path = "run-npm-aot/process.rs"]
mod process;

use options::Options;
use process::{effects, observation, observe, read_json, success};
use quench_node_test::case_process::CaseObservation;
use quench_node_test::inventory::sha256_hex;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const SELECTED_PACKAGES: usize = 300;
const SCHEMA_VERSION: u64 = 1;
const OBSERVATION_ENVIRONMENT: [(&str, &str); 2] = [("NO_COLOR", "1"), ("TZ", "UTC")];
const REMOVED_OBSERVATION_ENVIRONMENT: [&str; 2] = ["FORCE_COLOR", "DEBUG"];

fn stage(result: Result<Value, String>) -> Value {
    result.unwrap_or_else(|error| json!({"status":"observation_error","error":error}))
}

fn file_digest(path: &Path) -> Result<String, String> {
    fs::read(path)
        .map(|bytes| sha256_hex(&bytes))
        .map_err(|e| e.to_string())
}

fn count_true(records: &[Value], key: &str) -> usize {
    records.iter().filter(|row| row[key] == true).count()
}

fn save_report(path: &Path, report: &Value) -> Result<(), String> {
    fs::write(
        path,
        serde_json::to_vec_pretty(report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn git_output(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("source provenance failed".into());
    }
    String::from_utf8(output.stdout)
        .map(|s| s.trim().to_owned())
        .map_err(|e| e.to_string())
}

// npm's os/cpu selectors include positive alternatives and explicit exclusions.
fn target_matches(selectors: &Value, target: &str) -> bool {
    let Some(selectors) = selectors.as_array() else {
        return selectors.is_null();
    };
    let names = selectors
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    !names
        .iter()
        .any(|name| name.strip_prefix('!') == Some(target))
        && (!names.iter().any(|name| !name.starts_with('!'))
            || names.contains(&target)
            || names.contains(&"any"))
}

fn package_platform(metadata: Option<&Value>, node: &Value) -> Value {
    let Some(metadata) = metadata else {
        return json!({"compatible":false,"reason":"installation metadata unavailable"});
    };
    let os = node["platform"].as_str().unwrap_or("");
    let arch = node["arch"].as_str().unwrap_or("");
    let libc = node["libc"].as_str();
    let libc_matches = metadata["libc"].is_null()
        || os != "linux"
        || libc.is_some_and(|target| target_matches(&metadata["libc"], target));
    json!({"compatible":target_matches(&metadata["os"],os) && target_matches(&metadata["cpu"],arch) && libc_matches,
        "os":metadata["os"],"cpu":metadata["cpu"],"libc":metadata["libc"]})
}

fn compile(options: &Options, entry: &Path, directory: &Path) -> Result<Value, String> {
    let binary = directory.join("native");
    let report = directory.join("compile.json");
    let command = options.compile(entry, &binary, &report);
    let observed = observe(command, directory, options.compile_timeout)?;
    let payload = if report.exists() {
        stage(read_json(&report))
    } else {
        Value::Null
    };
    let emitted = success(&observed) && binary.is_file() && payload["status"] == "compiled";
    let identity = if emitted {
        let bytes = fs::read(&binary).map_err(|e| e.to_string())?;
        json!({"bytes":bytes.len(),"sha256":sha256_hex(&bytes),"path":binary})
    } else {
        Value::Null
    };
    Ok(
        json!({"observation":observation(&observed),"report":payload,"linked":emitted,"executable":identity}),
    )
}

fn scenario(
    options: &Options,
    entry: &Path,
    package: &str,
    executable: &Path,
    native: bool,
) -> Result<Value, String> {
    let working = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut command = Command::new(executable);
    if !native {
        command.arg(entry);
    }
    command.arg(package);
    let observed = observe(command, working.path(), options.execute_timeout)?;
    let checks = working.path().join("function-checks.json");
    let marker = format!("npm-behavior-ok:{package}\n");
    let completed =
        success(&observed) && observed.stdout == marker.as_bytes() && observed.stderr.is_empty();
    Ok(
        json!({"observation":observation(&observed),"completed_contract":completed,
        "function_checks":if checks.exists(){read_json(&checks)?}else{Value::Null},"effects":effects(working.path())?}),
    )
}

/// Identifies the Node oracle and returns its identity with the builtin module names.
fn node_oracle(node: &Path) -> Result<(Value, BTreeSet<String>), String> {
    let output = Command::new(node)
        .args(["-p", "JSON.stringify({version:process.version,platform:process.platform,arch:process.arch,builtins:require('node:module').builtinModules,libc:process.report.getReport().header.glibcVersionRuntime?'glibc':null,resources:{parallelism:require('node:os').availableParallelism(),cpu:require('node:os').cpus()[0]?.model,memory:require('node:os').totalmem(),osRelease:require('node:os').release()}})"])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("Node oracle identification failed".into());
    }
    let identity: Value = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    let builtins: BTreeSet<String> = identity["builtins"]
        .as_array()
        .ok_or("missing builtin names")?
        .iter()
        .filter_map(Value::as_str)
        .map(|name| name.trim_start_matches("node:").to_owned())
        .collect();
    Ok((identity, builtins))
}

fn selected_packages(packages: Value) -> Result<Vec<Value>, String> {
    let Value::Array(packages) = packages else {
        return Err("missing package inventory".into());
    };
    if packages.len() != SELECTED_PACKAGES || !unique_names(&packages) {
        return Err("expected exactly 300 unique selected packages".into());
    }
    Ok(packages)
}

fn unique_names(packages: &[Value]) -> bool {
    let mut unique = BTreeSet::new();
    packages.iter().all(|package| {
        package["name"]
            .as_str()
            .is_some_and(|name| unique.insert(name))
    })
}

/// Shared state of one qualification: the oracle, the pinned corpus and the shared native build.
struct Run {
    options: Options,
    root: PathBuf,
    suite: PathBuf,
    scenario_path: PathBuf,
    packages: Vec<Value>,
    node: Value,
    builtin_names: BTreeSet<String>,
    shared: Value,
    shared_directory: tempfile::TempDir,
}

/// Counts of a finished matrix, derived from its records and the inventory.
struct Tally {
    complete: bool,
    passes: usize,
    declaration_passes: usize,
    runtime_entries: usize,
    declaration_entries: usize,
}

impl Run {
    fn start(options: Options) -> Result<Self, String> {
        let root = fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .map_err(|e| e.to_string())?;
        let suite = root.join("tests/npm-top300");
        let mut inventory = read_json(&suite.join("inventory.json"))?;
        let packages = selected_packages(inventory["packages"].take())?;
        let (node, builtin_names) = node_oracle(&options.node)?;
        let scenario_path = suite.join("scenario.mjs");
        let shared_directory = tempfile::tempdir().map_err(|e| e.to_string())?;
        let shared = stage(compile(&options, &scenario_path, shared_directory.path()));
        Ok(Self {
            options,
            root,
            suite,
            scenario_path,
            packages,
            node,
            builtin_names,
            shared,
            shared_directory,
        })
    }

    fn initial_report(&self) -> Result<Value, String> {
        let options = &self.options;
        let suite = &self.suite;
        Ok(
            json!({"schema_version":SCHEMA_VERSION,"mode":"aot","scope":"Original behavioral scenarios and separate package-entry admission/init probes; import initialization never proves callable behavior. Declaration checks are distinct from native runtime passes.",
            "source_revision":git_output(&self.root,&["rev-parse","HEAD"])?,"source_dirty":!git_output(&self.root,&["status","--porcelain"])?.is_empty(),
            "process_environment":{"set":OBSERVATION_ENVIRONMENT,"remove":REMOVED_OBSERVATION_ENVIRONMENT},"target_host":format!("{}-{}",std::env::consts::ARCH,std::env::consts::OS),
            "node":self.node,"node_sha256":file_digest(&options.node)?,
            "sdk_report":options.sdk_report.as_ref().map(|path|fs::read(path).map(|bytes|json!({"path":path,"sha256":sha256_hex(&bytes)}))).transpose().map_err(|e|e.to_string())?,
            "compiler":options.compiler,"compiler_sha256":file_digest(&options.compiler)?,"profile":options.profile,
            "compile_timeout_seconds":options.compile_timeout.as_secs(),"execute_timeout_seconds":options.execute_timeout.as_secs(),
            "inventory_sha256":file_digest(&suite.join("inventory.json"))?,"lock_sha256":file_digest(&suite.join("package-lock.json"))?,
            "scenario_sha256":file_digest(&self.scenario_path)?,
            "shared_scenario_compilation":self.shared,"filtered":options.filter.is_some(),"records":[],"complete":false,"qualified":false}),
        )
    }

    fn observe_packages(&self, report: &mut Value) -> Result<(), String> {
        for package in &self.packages {
            let name = package["name"].as_str().ok_or("missing package name")?;
            if self
                .options
                .filter
                .as_ref()
                .is_some_and(|filter| filter != name)
            {
                continue;
            }
            let row = self.package_row(package, name);
            println!(
                "{name}: native_behavior_pass={}, probe_linked={}",
                row["native_behavior_pass"], row["package_entry_probe"]["linked"]
            );
            report["records"]
                .as_array_mut()
                .ok_or("invalid matrix records")?
                .push(row);
            save_report(&self.options.output, report)?;
        }
        Ok(())
    }

    fn package_row(&self, package: &Value, name: &str) -> Value {
        let installation = package["installation"].as_str().unwrap_or(name);
        let metadata = read_json(
            &self
                .suite
                .join("node_modules")
                .join(installation)
                .join("package.json"),
        );
        let installed = metadata
            .as_ref()
            .ok()
            .is_some_and(|metadata| metadata["version"] == package["version"]);
        let oracle = stage(scenario(
            &self.options,
            &self.scenario_path,
            name,
            &self.options.node,
            false,
        ));
        let platform = package_platform(metadata.as_ref().ok(), &self.node);
        let native = self.native_scenario(name);
        let declarations = package["types_only"] == true;
        let probe = if declarations {
            json!({"status":"not_applicable","reason":"type-only package; declaration consumers remain separate"})
        } else if !installed {
            json!({"status":"blocked","reason":"selected installation/version unavailable"})
        } else {
            stage(
                metadata
                    .as_ref()
                    .map_err(Clone::clone)
                    .and_then(|metadata| self.entry_probe(name, installation, metadata)),
            )
        };
        let behavioral = native_behavior_pass(declarations, installed, &platform, &oracle, &native);
        json!({"package":package,"installed_version_matches":installed,"installed_metadata":metadata.as_ref().ok(),"platform":platform,"installation_error":metadata.err(),
            "oracle_scenario":oracle,"native_scenario":native,"package_entry_probe":probe,"declarations_only":declarations,
            "native_behavior_pass":behavioral,"declaration_oracle_pass":declarations && installed && oracle["completed_contract"] == true})
    }

    fn native_scenario(&self, name: &str) -> Value {
        if self.shared["linked"] == true {
            stage(scenario(
                &self.options,
                &self.scenario_path,
                name,
                &self.shared_directory.path().join("native"),
                true,
            ))
        } else {
            json!({"status":"blocked","compilation_ref":"shared_scenario_compilation"})
        }
    }

    /// Compiles an import of one package entry; when it links, compares its initialization with Node.
    fn entry_probe(
        &self,
        name: &str,
        installation: &str,
        metadata: &Value,
    ) -> Result<Value, String> {
        let directory = tempfile::tempdir().map_err(|e| e.to_string())?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            self.suite.join("node_modules"),
            directory.path().join("node_modules"),
        )
        .map_err(|e| e.to_string())?;
        #[cfg(not(unix))]
        return Err("package probe isolation requires directory symlink support".into());
        let specifier = self.entry_specifier(name, installation, metadata);
        let marker = format!("npm-aot-import-ok:{name}");
        let input = import_source(&specifier, &marker)?;
        let entry = directory.path().join("entry.mjs");
        fs::write(&entry, &input).map_err(|e| e.to_string())?;
        let mut result = compile(&self.options, &entry, directory.path())?;
        result["input"] =
            json!({"source":input,"sha256":sha256_hex(input.as_bytes()),"specifier":specifier});
        if result["linked"] == true {
            initialization_match(
                &self.options,
                &entry,
                &directory.path().join("native"),
                &marker,
                &mut result,
            )?;
        }
        Ok(result)
    }

    fn entry_specifier(&self, name: &str, installation: &str, metadata: &Value) -> String {
        if !self.builtin_names.contains(name) {
            return installation.to_owned();
        }
        let main = metadata["main"].as_str().unwrap_or("index.js");
        self.suite
            .join("node_modules")
            .join(installation)
            .join(main)
            .to_string_lossy()
            .into_owned()
    }

    fn finish_report(&self, report: &mut Value) -> Result<bool, String> {
        let records = report["records"]
            .as_array()
            .ok_or("missing matrix records")?;
        if records.is_empty() {
            return Err("package filter selected no packages".into());
        }
        let tally = self.tally(records);
        report["complete"] = json!(tally.complete);
        report["native_behavior_passes"] = json!(tally.passes);
        report["declaration_oracle_passes"] = json!(tally.declaration_passes);
        report["runtime_entries"] = json!(tally.runtime_entries);
        report["declaration_entries"] = json!(tally.declaration_entries);
        report["source_dirty_at_finish"] =
            json!(!git_output(&self.root, &["status", "--porcelain"])?.is_empty());
        report["source_revision_at_finish"] =
            json!(git_output(&self.root, &["rev-parse", "HEAD"])?);
        report["qualified"] = json!(qualified(report, &tally));
        save_report(&self.options.output, report)?;
        Ok(report["qualified"] == true)
    }

    fn tally(&self, records: &[Value]) -> Tally {
        let runtime_entries = self
            .packages
            .iter()
            .filter(|package| package["types_only"] != true)
            .count();
        Tally {
            complete: self.options.filter.is_none() && records.len() == SELECTED_PACKAGES,
            passes: count_true(records, "native_behavior_pass"),
            declaration_passes: count_true(records, "declaration_oracle_pass"),
            runtime_entries,
            declaration_entries: self.packages.len() - runtime_entries,
        }
    }
}

fn import_source(specifier: &str, marker: &str) -> Result<String, String> {
    Ok(format!(
        "import * as namespace from {};\nconsole.log({});\n",
        serde_json::to_string(specifier).map_err(|e| e.to_string())?,
        serde_json::to_string(marker).map_err(|e| e.to_string())?
    ))
}

/// Runs a linked probe entry under Node and under the native build, recording both and their agreement.
fn initialization_match(
    options: &Options,
    entry: &Path,
    native: &Path,
    marker: &str,
    result: &mut Value,
) -> Result<(), String> {
    let oracle_directory = tempfile::tempdir().map_err(|e| e.to_string())?;
    let native_directory = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut node = Command::new(&options.node);
    node.arg(entry);
    let oracle = observe(node, oracle_directory.path(), options.execute_timeout)?;
    let built = observe(
        Command::new(native),
        native_directory.path(),
        options.execute_timeout,
    )?;
    let oracle_effects = effects(oracle_directory.path())?;
    let native_effects = effects(native_directory.path())?;
    result["initialization_match"] =
        json!(initialization_agrees(&oracle, &built, marker) && oracle_effects == native_effects);
    result["node"] = observation(&oracle);
    result["native"] = observation(&built);
    result["node_effects"] = oracle_effects;
    result["native_effects"] = native_effects;
    Ok(())
}

fn initialization_agrees(oracle: &CaseObservation, native: &CaseObservation, marker: &str) -> bool {
    success(oracle)
        && success(native)
        && oracle.stdout == format!("{marker}\n").as_bytes()
        && oracle.stdout == native.stdout
        && oracle.stderr == native.stderr
}

fn native_behavior_pass(
    declarations: bool,
    installed: bool,
    platform: &Value,
    oracle: &Value,
    native: &Value,
) -> bool {
    !declarations
        && installed
        && platform["compatible"] == true
        && oracle["completed_contract"] == true
        && native["completed_contract"] == true
        && oracle["function_checks"] == native["function_checks"]
        && oracle["effects"] == native["effects"]
}

fn qualified(report: &Value, tally: &Tally) -> bool {
    tally.complete
        && report["source_dirty"] == false
        && report["source_dirty_at_finish"] == false
        && report["source_revision"] == report["source_revision_at_finish"]
        && tally.passes == tally.runtime_entries
        && tally.declaration_passes == tally.declaration_entries
}

fn run_qualification(options: Options) -> Result<bool, String> {
    let run = Run::start(options)?;
    let mut report = run.initial_report()?;
    save_report(&run.options.output, &report)?;
    run.observe_packages(&mut report)?;
    run.finish_report(&mut report)
}

fn main() -> Result<(), String> {
    if run_qualification(Options::parse()?)? {
        Ok(())
    } else {
        Err("npm AOT qualification incomplete; all observations retained".into())
    }
}

#[cfg(test)]
#[path = "run-npm-aot/tests.rs"]
mod tests;
