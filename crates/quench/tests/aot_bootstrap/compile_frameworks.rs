//! AOT bootstrap fixtures: compile frameworks.

use super::*;

pub(super) fn pinned_support_report() -> String {
    use std::fs;
    let report = fs::read_to_string(
        std::env::var_os("QUENCH_NATIVE_BUILD_REPORT").expect("Cargo artifact report"),
    )
    .unwrap();
    // The producer rebuild can replace Cargo's top-level copy after the SDK
    // report was captured. The harness pins its exact dependency artifacts.
    report
        .lines()
        .map(|line| {
            let mut artifact: serde_json::Value = serde_json::from_str(line).unwrap();
            if artifact["reason"] == "compiler-artifact" {
                let variable = match artifact["target"]["name"].as_str() {
                    Some("quench") => Some("QUENCH_NATIVE_NODE_RLIB"),
                    Some("quench_runtime") => Some("QUENCH_NATIVE_RUNTIME_RLIB"),
                    _ => None,
                };
                if let Some(variable) = variable {
                    artifact["filenames"] = serde_json::json!([std::env::var(variable).unwrap()]);
                }
            }
            serde_json::to_string(&artifact).unwrap()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn assert_reduced_payload(report: &serde_json::Value, executable: &Path) {
    assert_eq!(report["symbol_audit_stage"], "before_symbol_removal");
    assert_eq!(report["startup_options_binding_time"], "runtime");
    let footprint = &report["footprint_before_symbol_removal"];
    let code_bytes = footprint["code_bytes"].as_u64().unwrap();
    assert!(code_bytes > 0);
    assert_eq!(
        footprint["code_spans_by_symbol_root"]
            .as_object()
            .unwrap()
            .values()
            .map(|bytes| bytes.as_u64().unwrap())
            .sum::<u64>(),
        code_bytes
    );
    let interface = &report["dynamic_interface"];
    let linked = interface["linked"].as_array().unwrap();
    let required = interface["required"].as_array().unwrap();
    for name in required {
        assert!(linked.contains(name), "missing ABI export {name}");
    }
    #[cfg(target_os = "macos")]
    assert_eq!(linked, required);
    let payload = &report["payload_reduction"];
    let bytes = std::fs::metadata(executable).unwrap().len();
    assert_eq!(report["binary_bytes"], bytes);
    assert_eq!(payload["binary_bytes"], bytes);
    assert!(bytes < payload["unstripped_bytes"].as_u64().unwrap());
    assert!(
        payload["symbols_after"].as_u64().unwrap() < payload["symbols_before"].as_u64().unwrap()
    );
    assert!(payload["preserved_runtime_sections"].as_u64().unwrap() > 0);
}

pub(super) fn link_images(inputs: &quench::aot::NativeImageInputs, executable: &Path) {
    let support = quench::aot::NativeSupport::from_cargo_report(&pinned_support_report()).unwrap();
    support
        .link(
            inputs,
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/aot-bootstrap/driver.rs"),
            executable,
        )
        .unwrap();
}

pub(super) fn qualify_compile_command_frameworks(profile: &str, support: Option<String>) {
    use std::{fs, process::Command};
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/npm-perf/workloads");
    let app_root = fixtures.parent().unwrap().canonicalize().unwrap();
    let node = framework_node_path();
    let (directory, sdk_report) = prepare_framework_directory(profile, &support);
    for fixture in [
        "react-ssr.cjs",
        "react-ssr.cts",
        "next-route-generate.cjs",
        "next-route-generate.cts",
    ] {
        let original = fixtures.join(fixture).canonicalize().unwrap();
        let sources = directory.join(format!("{fixture}-sources"));
        copy_framework_fixture(&original, &app_root, &sources);
        let entry = sources.join(original.strip_prefix(&app_root).unwrap());
        let executable = directory.join(fixture);
        let report = directory.join(format!("{fixture}.json"));
        compile_framework_entry(
            &entry,
            &executable,
            &report,
            &sdk_report,
            &support,
            profile,
            fixture,
        );
        let oracle = run_framework_native(Command::new(&node).arg(&entry), &directory, fixture);
        fs::remove_dir_all(&sources).unwrap();
        assert_eq!(
            run_framework_native(&mut Command::new(&executable), &directory, fixture),
            oracle
        );
        let report: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
        assert_framework_report(&report, &executable, profile);
        report_framework_parity(fixture, &executable);
    }
}

fn framework_node_path() -> String {
    use std::process::Command;
    let node = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
        .args(["-p", "process.execPath"])
        .output()
        .unwrap();
    assert!(node.status.success());
    let node = String::from_utf8(node.stdout).unwrap().trim().to_owned();
    node
}

fn prepare_framework_directory(
    profile: &str,
    support: &Option<String>,
) -> (std::path::PathBuf, std::path::PathBuf) {
    use std::fs;
    // Exercise spaces and commas through rustc and the platform linker.
    let directory = std::env::temp_dir().join(format!(
        "quench cli, frameworks-{profile}-{}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    let sdk_report = directory.join("support.jsonl");
    if let Some(support) = &support {
        fs::write(&sdk_report, support).unwrap();
    }
    (directory, sdk_report)
}

fn report_framework_parity(fixture: &str, executable: &std::path::PathBuf) {
    eprintln!(
        "compile command {fixture}: Node parity after source removal; executable={}",
        executable.display()
    );
}

fn copy_framework_fixture(
    original: &std::path::PathBuf,
    app_root: &std::path::PathBuf,
    sources: &std::path::PathBuf,
) {
    let mut manifest = SourceManifest::default();
    let graph = manifest.add_module_graph(&original).unwrap();
    copy_graph_sources(&graph, &app_root, &sources);
}

fn compile_framework_entry(
    entry: &std::path::PathBuf,
    executable: &std::path::PathBuf,
    report: &std::path::PathBuf,
    sdk_report: &std::path::PathBuf,
    support: &Option<String>,
    profile: &str,
    fixture: &str,
) {
    use std::process::Command;
    let mut compiler = Command::new(env!("CARGO_BIN_EXE_quench"));
    compiler
        .arg("compile")
        .arg("--engine-fallback")
        .arg(&entry)
        .arg("-o")
        .arg(&executable)
        .arg("--report")
        .arg(&report);
    if support.is_some() {
        compiler
            .args(["--profile", profile])
            .arg("--sdk-report")
            .arg(&sdk_report);
    }
    let compiled = compiler.output().unwrap();
    assert!(
        compiled.status.success(),
        "compile {fixture}: {}",
        String::from_utf8_lossy(&compiled.stderr)
    );
}

fn assert_framework_report(
    report: &serde_json::Value,
    executable: &std::path::PathBuf,
    profile: &str,
) {
    assert_reduced_payload(&report, &executable);
    assert_eq!(report["status"], "compiled");
    assert_eq!(report["execution_mode"], "native_only");
    assert_eq!(report["source_compilation"], false);
    assert_eq!(report["js_source_frontend"], false);
    assert_eq!(report["bytecode_interpreter"], false);
    assert_eq!(report["requested_support_profile"], profile);
    assert_eq!(report["payload_minimal"], false);
    assert!(report["sdk_source_views"].as_u64().unwrap() > 0);
    assert!(!report["retained_support"].as_array().unwrap().is_empty());
}

fn run_framework_native(
    command: &mut std::process::Command,
    directory: &std::path::Path,
    fixture: &str,
) -> serde_json::Value {
    let result = command
        .env_clear()
        .env("NODE_ENV", "release")
        .env("QUENCH_BENCH_ROUNDS", "20")
        .env("QUENCH_BENCH_WARMUPS", "5")
        .current_dir(&directory)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{fixture}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(
        result.stderr.is_empty(),
        "{fixture}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let mut value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    value.as_object_mut().unwrap().remove("elapsedMs");
    value.as_object_mut().unwrap().remove("operationsPerSecond");
    value
}

pub(super) fn copy_graph_sources(
    graph: &quench::aot::DependencyGraph,
    original_root: &Path,
    target_root: &Path,
) {
    use std::{collections::BTreeSet, fs};
    let mut packages = BTreeSet::new();
    for (path, file) in &graph.files {
        let target = target_root.join(path.strip_prefix(original_root).unwrap());
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, file.bytes.as_ref()).unwrap();
        let mut directory = path.parent();
        while let Some(parent) = directory.filter(|parent| parent.starts_with(original_root)) {
            let package = parent.join("package.json");
            if package.is_file() {
                packages.insert(package);
            }
            directory = parent.parent();
        }
    }
    for package in packages {
        let target = target_root.join(package.strip_prefix(original_root).unwrap());
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::copy(package, target).unwrap();
    }
}

pub(super) fn write_static_esm_fixture(sources: &Path) -> std::path::PathBuf {
    use std::fs;
    fs::create_dir_all(sources).unwrap();
    let entry = sources.join("entry.mjs");
    fs::write(&entry, r#"
import { count, bump } from './dep.mjs';
import * as fsBare from 'fs';
import * as fsPrefixed from 'node:fs';
import legacy, { answer } from './legacy.cjs';
import data from './data.json' with { type: 'json' };
import * as first from './instance.mjs?tag=/../one';
import * as second from './instance.mjs?tag=/../two';
export function seed() { return 41; }
await Promise.resolve();
bump();
console.log(JSON.stringify({count,answer,legacy:legacy.answer,json:data.answer,
  builtinIdentity:fsBare === fsPrefixed,reader:typeof fsBare.readFile,
  first:first.id,second:second.id,firstUrl:first.url,secondUrl:second.url,
  requireType:typeof require,seedText:seed.toString(),descriptor:Object.getOwnPropertyDescriptor(fsBare, 'readFile').enumerable}));
"#).unwrap();
    fs::write(sources.join("dep.mjs"), "import { seed } from './entry.mjs'; export let count = seed(); export function bump() { count++; }").unwrap();
    fs::write(sources.join("legacy.cjs"), "exports.answer = 42;").unwrap();
    fs::write(sources.join("data.json"), "{\"answer\":43}").unwrap();
    fs::write(sources.join("instance.mjs"), "globalThis.moduleInstances = (globalThis.moduleInstances || 0) + 1; export const id = globalThis.moduleInstances; export const url = import.meta.url;").unwrap();
    entry
}

pub(super) fn write_typescript_esm_fixture(
    directory: &std::path::Path,
    extension: &str,
) -> std::path::PathBuf {
    use std::fs;
    fs::create_dir_all(directory).unwrap();
    write_typescript_package_json(directory, extension);
    let entry = directory.join(format!("entry.{extension}"));
    fs::write(
        &entry,
        r#"
import type { Missing } from './never-present.mts';
export type { MissingAgain } from './also-missing.mts';
export type * from './missing-star.mts';
import { type Shape, value, bump, erased, asserted } from './dep.mts';
import { type Side } from './side.mts';
import * as ns from './dep.mts';
interface Local { value: number }
export interface Exported { value: number }
export type Alias = Local;
export { type Local };
const result: number = erased('text' as unknown as number);
await Promise.resolve();
bump();
console.log(JSON.stringify({result, asserted:asserted(false as unknown as number),
  value, keys:Object.keys(ns), effects:globalThis.typedSideEffects,
  requireType:typeof require, descriptor:Object.getOwnPropertyDescriptor(ns, 'value')}));
"#,
    )
    .unwrap();
    write_typescript_support_modules(directory);
    entry
}

fn write_typescript_package_json(directory: &std::path::Path, extension: &str) {
    use std::fs;
    fs::write(
        directory.join("package.json"),
        if extension == "mts" {
            r#"{"type":"commonjs"}"#
        } else {
            r#"{"type":"module"}"#
        },
    )
    .unwrap();
}

fn write_typescript_support_modules(directory: &std::path::Path) {
    use std::fs;
    fs::write(
        directory.join("dep.mts"),
        r#"
export interface Shape { value: number }
export let value: number = 40;
export function bump(): void { value++; }
export function erased(input: number): number { return input + 1; }
export function asserted(input: unknown): number { return (input as number) + 1; }
"#,
    )
    .unwrap();
    fs::write(
        directory.join("side.mts"),
        "export interface Side {}
globalThis.typedSideEffects = (globalThis.typedSideEffects || 0) + 1;
",
    )
    .unwrap();
}
