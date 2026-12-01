//! AOT bootstrap tests: typescript esm.

use super::*;

#[test]
#[ignore = "explicit default release compile/link qualification"]
fn release_compile_preserves_typescript_values_arguments_and_exit_lifecycle() {
    use std::{fs, process::Command};
    let directory = std::env::temp_dir().join(format!("quench-cli-release-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let entry = directory.join("sound.cts");
    fs::write(
        &entry,
        r#"
function add(value: number): number { return value + 1; }
const input = "7" as unknown as number;
console.log(JSON.stringify([typeof input, add(input), Number.isNaN(input), process.argv.slice(2)]));
process.on("exit", (code: number) => console.log("exit", code));
process.exitCode = 7;
"#,
    )
    .unwrap();
    let executable = directory.join("program");
    let report = directory.join("report.json");
    compile_release_entry(&entry, &executable, &report);
    let oracle = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
        .arg(&entry)
        .arg("guest value, spaces")
        .output()
        .unwrap();
    fs::remove_file(entry).unwrap();
    let native = run_release_native(&directory, &executable);
    assert_eq!(native.status.code(), oracle.status.code());
    assert_eq!(native.stdout, oracle.stdout);
    assert_eq!(native.stderr, oracle.stderr);
    let report: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    assert_eq!(report["requested_support_profile"], "release");
    assert_eq!(report["support_artifacts"]["rust_lto"], true);
    assert_eq!(report["payload_minimal"], false);
    eprintln!(
        "release compile: sound TS values, argv and exit lifecycle matched Node; executable={}",
        executable.display()
    );
}

fn run_release_native(
    directory: &std::path::PathBuf,
    executable: &std::path::PathBuf,
) -> std::process::Output {
    use std::process::Command;
    let native = Command::new(&executable)
        .arg("guest value, spaces")
        .env_clear()
        .current_dir(&directory)
        .output()
        .unwrap();
    native
}

fn compile_release_entry(
    entry: &std::path::PathBuf,
    executable: &std::path::PathBuf,
    report: &std::path::PathBuf,
) {
    use std::process::Command;
    let compiled = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg("compile")
        .arg(&entry)
        .arg("-o")
        .arg(&executable)
        .arg("--report")
        .arg(&report)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
}

#[test]
fn typescript_esm_graph_erases_type_edges_without_assuming_value_types() {
    use std::{fs, process::Command};
    let directory =
        std::env::temp_dir().join(format!("quench-ts-esm-graph-{}", std::process::id()));
    for extension in ["mts", "ts"] {
        let root = directory.join(extension);
        let entry = write_typescript_esm_fixture(&root, extension);
        let mut manifest = SourceManifest::default();
        let graph = manifest.add_module_graph(&entry).unwrap();
        assert!(graph.requirements.is_empty(), "{:?}", graph.requirements);
        assert_eq!(graph.files.len(), 3);
        assert!(
            manifest
                .assets()
                .modules
                .values()
                .all(|(_, typescript)| *typescript)
        );
        manifest.compile().unwrap();
        let oracle = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
            .arg(&entry)
            .output()
            .unwrap();
        assert!(
            oracle.status.success(),
            "{}",
            String::from_utf8_lossy(&oracle.stderr)
        );
        let output: serde_json::Value = serde_json::from_slice(&oracle.stdout).unwrap();
        assert_eq!(output["result"], "text1");
        assert_eq!(output["asserted"], 1);
        assert_eq!(output["effects"], 1);
        assert_jit_modes_match(&entry, &oracle);
    }
    fs::remove_dir_all(directory).unwrap();
}

fn assert_jit_modes_match(entry: &std::path::PathBuf, oracle: &std::process::Output) {
    use std::process::Command;
    for jit in [false, true] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quench"));
        if !jit {
            command.arg("--no-jit");
        }
        let actual = command.arg(&entry).output().unwrap();
        assert_eq!(
            actual.status.code(),
            oracle.status.code(),
            "{}",
            String::from_utf8_lossy(&actual.stderr)
        );
        assert_eq!(actual.stdout, oracle.stdout);
        assert_eq!(actual.stderr, oracle.stderr);
    }
}

#[test]
#[ignore = "explicit source-independent TypeScript ESM compile/link qualification"]
fn compile_command_preserves_typescript_esm_after_source_removal() {
    use std::fs;
    let directory =
        std::env::temp_dir().join(format!("quench ts esm sources, {}", std::process::id()));
    let sources = directory.join("sources");
    let entry = write_typescript_esm_fixture(&sources, "mts");
    let oracle = run_typescript_oracle(&entry);
    let sdk = directory.join("support.jsonl");
    fs::write(&sdk, pinned_support_report()).unwrap();
    let binary = directory.join("program");
    let report = directory.join("report.json");
    compile_typescript_esm_entry(&entry, &sdk, &binary, &report);
    fs::remove_dir_all(&sources).unwrap();
    let native = run_typescript_native(&binary, &directory);
    assert_eq!(
        native.status.code(),
        oracle.status.code(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(native.stdout, oracle.stdout);
    assert_eq!(native.stderr, oracle.stderr);
    let report: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    assert_reduced_payload(&report, &binary);
    assert_eq!(report["bytecode_interpreter"], false);
    assert_eq!(report["js_source_frontend"], false);
    eprintln!(
        "TypeScript ESM type-only edges and unsound assertions matched Node after source removal: {}",
        binary.display()
    );
}

fn run_typescript_oracle(entry: &std::path::PathBuf) -> std::process::Output {
    use std::process::Command;
    let oracle = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
        .arg(&entry)
        .output()
        .unwrap();
    assert!(
        oracle.status.success(),
        "{}",
        String::from_utf8_lossy(&oracle.stderr)
    );
    oracle
}

fn run_typescript_native(
    binary: &std::path::PathBuf,
    directory: &std::path::PathBuf,
) -> std::process::Output {
    use std::process::Command;
    let native = Command::new(&binary)
        .env_clear()
        .current_dir(&directory)
        .output()
        .unwrap();
    native
}

fn compile_typescript_esm_entry(
    entry: &std::path::PathBuf,
    sdk: &std::path::PathBuf,
    binary: &std::path::PathBuf,
    report: &std::path::PathBuf,
) {
    use std::process::Command;
    let compile = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg("compile")
        .arg(&entry)
        .arg("-o")
        .arg(&binary)
        .args(["--profile", "iteration", "--sdk-report"])
        .arg(&sdk)
        .arg("--report")
        .arg(&report)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{}",
        String::from_utf8_lossy(&compile.stderr)
    );
}

#[test]
fn unscoped_typescript_type_import_does_not_force_module_goal() {
    use std::fs;
    let directory = std::env::temp_dir().join(format!("quench-ts-unscoped-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let entry = directory.join("entry.ts");
    fs::write(&entry, "import type { Missing } from './missing.mts';\nexport interface Shape {}\nexport type Alias = number;\nexport type * from './missing-star.mts';\nconst value: number = 42; console.log(typeof require, value);\n").unwrap();
    assert_eq!(
        quench::NodeHost::source_kind(&entry).unwrap(),
        quench_runtime::SourceKind::Script
    );
    let mut manifest = SourceManifest::default();
    let graph = manifest.add_module_graph(&entry).unwrap();
    assert!(graph.requirements.is_empty(), "{:?}", graph.requirements);
    assert_eq!(graph.files.len(), 1);
    manifest.compile().unwrap();
    assert_entry_matches_node(&entry);
    let entry = directory.join("module.ts");
    fs::write(directory.join("side.mts"), "export interface Shape {}\n").unwrap();
    fs::write(
        &entry,
        "import { type Shape } from './side.mts'; console.log(typeof require);\n",
    )
    .unwrap();
    assert_eq!(
        quench::NodeHost::source_kind(&entry).unwrap(),
        quench_runtime::SourceKind::Module
    );
    let mut manifest = SourceManifest::default();
    let graph = manifest.add_module_graph(&entry).unwrap();
    assert!(graph.requirements.is_empty(), "{:?}", graph.requirements);
    assert_eq!(graph.files.len(), 2);
    manifest.compile().unwrap();
    assert_entry_matches_node(&entry);
    fs::remove_dir_all(directory).unwrap();
}

fn assert_entry_matches_node(entry: &std::path::PathBuf) {
    use std::process::Command;
    let oracle = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
        .arg(&entry)
        .output()
        .unwrap();
    assert!(
        oracle.status.success(),
        "{}",
        String::from_utf8_lossy(&oracle.stderr)
    );
    assert_jit_modes_match(&entry, &oracle);
}

#[cfg(unix)]
#[test]
fn typescript_symlink_uses_real_package_scope() {
    use std::{fs, os::unix::fs::symlink, process::Command};
    let directory = std::env::temp_dir().join(format!("quench-ts-symlink-{}", std::process::id()));
    let scoped = directory.join("scoped");
    fs::create_dir_all(&scoped).unwrap();
    fs::write(scoped.join("package.json"), r#"{"type":"module"}"#).unwrap();
    let original = scoped.join("entry.ts");
    fs::write(
        &original,
        "const value: number = 42; console.log(typeof require, value);\n",
    )
    .unwrap();
    let entry = directory.join("linked.ts");
    symlink(&original, &entry).unwrap();
    assert_eq!(
        quench::NodeHost::source_kind(&entry).unwrap(),
        quench_runtime::SourceKind::Module
    );
    let oracle = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
        .arg(&entry)
        .output()
        .unwrap();
    assert!(
        oracle.status.success(),
        "{}",
        String::from_utf8_lossy(&oracle.stderr)
    );
    assert_jit_modes_match(&entry, &oracle);
    fs::remove_dir_all(directory).unwrap();
}
