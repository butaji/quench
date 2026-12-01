use quench::aot::SourceManifest;
use quench_layers::engine::{emit_native_module, lower_native_js_module};
use quench_runtime::{HostScriptOptions, NativeJsCompiler, NativeSourceKey};
use std::path::Path;
#[path = "aot_bootstrap/bootstrap_images.rs"]
mod bootstrap_images;
#[path = "aot_bootstrap/captured_references.rs"]
mod captured_references;
#[path = "aot_bootstrap/commonjs_sources.rs"]
mod commonjs_sources;
#[path = "aot_bootstrap/dynamic_import_scope.rs"]
mod dynamic_import_scope;
#[path = "aot_bootstrap/execution_only_pinned.rs"]
mod execution_only_pinned;
#[path = "aot_bootstrap/filesystem_namespace.rs"]
mod filesystem_namespace;
#[path = "aot_bootstrap/filesystem_watch.rs"]
mod filesystem_watch;
#[path = "aot_bootstrap/framework_html_responses.rs"]
mod framework_html_responses;
#[path = "aot_bootstrap/framework_images.rs"]
mod framework_images;
#[path = "aot_bootstrap/literal_function_constructors.rs"]
mod literal_function_constructors;
#[path = "aot_bootstrap/loader_aliases.rs"]
mod loader_aliases;
#[path = "aot_bootstrap/native_capabilities.rs"]
mod native_capabilities;
#[path = "aot_bootstrap/process_and_streams.rs"]
mod process_and_streams;
#[path = "aot_bootstrap/static_esm_graph.rs"]
mod static_esm_graph;
#[path = "aot_bootstrap/typescript_esm.rs"]
mod typescript_esm;
#[path = "aot_bootstrap/wasm_modules.rs"]
mod wasm_modules;

fn pinned_support_report() -> String {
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

fn assert_reduced_payload(report: &serde_json::Value, executable: &Path) {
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

fn link_images(inputs: &quench::aot::NativeImageInputs, executable: &Path) {
    let support = quench::aot::NativeSupport::from_cargo_report(&pinned_support_report()).unwrap();
    support
        .link(
            inputs,
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/aot-bootstrap/driver.rs"),
            executable,
        )
        .unwrap();
}

fn qualify_compile_command_frameworks(profile: &str, support: Option<String>) {
    use std::{fs, process::Command};
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/npm-perf/workloads");
    let app_root = fixtures.parent().unwrap().canonicalize().unwrap();
    let node = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
        .args(["-p", "process.execPath"])
        .output()
        .unwrap();
    assert!(node.status.success());
    let node = String::from_utf8(node.stdout).unwrap().trim().to_owned();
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
    for fixture in [
        "react-ssr.cjs",
        "react-ssr.cts",
        "next-route-generate.cjs",
        "next-route-generate.cts",
    ] {
        let original = fixtures.join(fixture).canonicalize().unwrap();
        let mut manifest = SourceManifest::default();
        let graph = manifest.add_module_graph(&original).unwrap();
        let sources = directory.join(format!("{fixture}-sources"));
        copy_graph_sources(&graph, &app_root, &sources);
        let entry = sources.join(original.strip_prefix(&app_root).unwrap());
        let executable = directory.join(fixture);
        let report = directory.join(format!("{fixture}.json"));
        let mut compiler = Command::new(env!("CARGO_BIN_EXE_quench"));
        compiler
            .arg("compile")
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
        let run = |command: &mut Command| {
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
        };
        let oracle = run(Command::new(&node).arg(&entry));
        fs::remove_dir_all(&sources).unwrap();
        assert_eq!(run(&mut Command::new(&executable)), oracle);
        let report: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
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
        eprintln!(
            "compile command {fixture}: Node parity after source removal; executable={}",
            executable.display()
        );
    }
}

fn copy_graph_sources(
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

fn write_static_esm_fixture(sources: &Path) -> std::path::PathBuf {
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

fn write_typescript_esm_fixture(
    directory: &std::path::Path,
    extension: &str,
) -> std::path::PathBuf {
    use std::fs;
    fs::create_dir_all(directory).unwrap();
    fs::write(
        directory.join("package.json"),
        if extension == "mts" {
            r#"{"type":"commonjs"}"#
        } else {
            r#"{"type":"module"}"#
        },
    )
    .unwrap();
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
    entry
}

#[cfg(unix)]
fn qualify_runtime_loaded_node_api(profile: &str, support: Option<String>) {
    use std::{fs, process::Command};
    let directory = std::env::temp_dir().join(format!(
        "quench node api image, {profile}-{}",
        std::process::id()
    ));
    let sources = directory.join("sources");
    fs::create_dir_all(&sources).unwrap();
    let addon = directory.join("addon.node");
    let mut rustc = Command::new("rustc");
    rustc
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/aot-bootstrap/napi-addon.rs"))
        .args([
            "--edition=2024",
            "--crate-type=cdylib",
            "--crate-name=quench_napi_fixture",
            "-C",
            "panic=abort",
            "-o",
        ])
        .arg(&addon)
        .env("QUENCH_FIXTURE_NODE_API_VERSION", "8");
    #[cfg(target_os = "macos")]
    rustc.args(["-C", "link-arg=-Wl,-undefined,dynamic_lookup"]);
    let built = rustc.output().unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let entry = sources.join("entry.cjs");
    fs::write(
        &entry,
        r#"
const target = { exports: {} };
process.dlopen(target, process.argv[2]);
const increment = target.exports.increment;
console.log(JSON.stringify({answer:target.exports.answer, result:increment(41),
  name:increment.name, length:increment.length, keys:Object.keys(target.exports),
  descriptor:Object.getOwnPropertyDescriptor(target.exports, 'answer')}));
"#,
    )
    .unwrap();
    let oracle = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
        .arg(&entry)
        .arg(&addon)
        .output()
        .unwrap();
    assert!(
        oracle.status.success(),
        "{}",
        String::from_utf8_lossy(&oracle.stderr)
    );
    let sdk = directory.join("support.jsonl");
    if let Some(support) = &support {
        fs::write(&sdk, support).unwrap();
    }
    let binary = directory.join("program");
    let report = directory.join("report.json");
    let mut compiler = Command::new(env!("CARGO_BIN_EXE_quench"));
    compiler
        .arg("compile")
        .arg(&entry)
        .arg("-o")
        .arg(&binary)
        .args(["--profile", profile])
        .arg("--report")
        .arg(&report);
    if support.is_some() {
        compiler.arg("--sdk-report").arg(&sdk);
    }
    let compiled = compiler.output().unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    fs::remove_dir_all(&sources).unwrap();
    let native = Command::new(&binary)
        .arg(&addon)
        .env_clear()
        .current_dir(&directory)
        .output()
        .unwrap();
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
    assert!(
        report["dynamic_interface"]["linked"]
            .as_array()
            .unwrap()
            .iter()
            .any(|name| name == "napi_create_int32")
    );
    eprintln!(
        "Node-API dynamic registration/callback/value/descriptors matched Node after source removal: {}",
        binary.display()
    );
}

fn write_literal_import_fixture(directory: &Path, extension: &str) -> std::path::PathBuf {
    use std::fs;
    fs::create_dir_all(directory).unwrap();
    let entry = directory.join(format!("entry.{extension}"));
    let source = r#"
globalThis.importEvents = [];
const entryTurn = [];
let initialTurn;
process.nextTick(() => entryTurn.push('tick'));
queueMicrotask(() => entryTurn.push('queue'));
Promise.resolve().then(() => { entryTurn.push('promise'); initialTurn = entryTurn.slice(); });
function uncalled() { return import('./uncalled.mjs'); }
async function main() {
  const pending = import(('./dep.mts'));
  importEvents.push('returned');
  Promise.resolve().then(() => importEvents.push('microtask'));
  const first = await pending;
  const second = await import('./dep.mts');
  first.bump();
  const cachedOrder = [];
  const cached = import('./dep.mts');
  cached.then(() => cachedOrder.push('import'));
  Promise.resolve().then(() => cachedOrder.push('microtask'));
  await cached;
  const thenable = await import('./thenable.mjs');
  let firstError;
  try { await import('./throws.mjs'); } catch (error) { firstError = error; }
  let sameError = false;
  try { await import('./throws.mjs'); } catch (error) { sameError = firstError === error; }
  const json = await import('./data.json', { get with() {
    importEvents.push('with');
    return { get type() { importEvents.push('type'); return 'json'; } };
  } });
  const jsonOrder = [];
  const cachedJson = import('./data.json', { with: { type: 'json' } });
  cachedJson.then(() => jsonOrder.push('import'));
  Promise.resolve().then(() => jsonOrder.push('microtask'));
  await cachedJson;
  const legacy = await import('./legacy.cjs');
  const bare = await import('fs');
  const prefixed = await import('node:fs');
  const one = await import('./instance.mjs?tag=/../one');
  const two = await import('./instance.mjs?tag=/../two');
  console.log(JSON.stringify({events:importEvents, initialTurn, identity:first === second, value:first.value,
    typed:first.add('text'), cachedOrder, jsonOrder, thenable, sameError,
    error:[firstError.name, firstError.message], json:json.default.answer, legacy:legacy.answer,
    builtin:bare === prefixed, reader:typeof bare.readFile, instances:[one.id,two.id],
    urls:[one.url,two.url], uncalled:globalThis.uncalledEvaluated === true,
    descriptor:Object.getOwnPropertyDescriptor(first, 'value')}));
}
main().catch(error => { console.error(error); process.exitCode = 1; });
"#;
    let source = if matches!(extension, "cts" | "mts") {
        source.replace("import(('./dep.mts'))", "import(('./dep.mts' as string))")
    } else {
        source.to_owned()
    };
    fs::write(&entry, source).unwrap();
    fs::write(directory.join("dep.mts"), "importEvents.push('evaluate'); export let value: number = 40; export function bump(): void { value++; } export function add(value: number): number { return value + 1; }\n").unwrap();
    fs::write(directory.join("data.json"), r#"{"answer":42}"#).unwrap();
    fs::write(directory.join("legacy.cjs"), "exports.answer = 43;\n").unwrap();
    fs::write(directory.join("instance.mjs"), "globalThis.instanceCount = (globalThis.instanceCount || 0) + 1; export const id = globalThis.instanceCount; export const url = import.meta.url;\n").unwrap();
    fs::write(
        directory.join("thenable.mjs"),
        "export function then(resolve) { importEvents.push('then'); resolve(57); }\n",
    )
    .unwrap();
    fs::write(
        directory.join("throws.mjs"),
        "importEvents.push('throw-evaluate'); throw new TypeError('literal import rejection');\n",
    )
    .unwrap();
    fs::write(
        directory.join("uncalled.mjs"),
        "globalThis.uncalledEvaluated = true; throw Error('uncalled import must not evaluate');\n",
    )
    .unwrap();
    entry
}

fn qualify_literal_import_graphs(profile: &str, support: Option<String>) {
    use std::{fs, process::Command};
    let directory = std::env::temp_dir().join(format!(
        "quench literal native, {profile}-{}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    let sdk = directory.join("support.jsonl");
    if let Some(support) = &support {
        fs::write(&sdk, support).unwrap();
    }
    for extension in ["cjs", "cts", "mjs", "mts"] {
        let sources = directory.join(format!("{extension}-sources"));
        let entry = write_literal_import_fixture(&sources, extension);
        let oracle = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
            .arg(&entry)
            .output()
            .unwrap();
        assert!(
            oracle.status.success(),
            "{}",
            String::from_utf8_lossy(&oracle.stderr)
        );
        let binary = directory.join(extension);
        let report = directory.join(format!("{extension}.json"));
        let mut compiler = Command::new(env!("CARGO_BIN_EXE_quench"));
        compiler
            .arg("compile")
            .arg(&entry)
            .arg("-o")
            .arg(&binary)
            .args(["--profile", profile])
            .arg("--report")
            .arg(&report);
        if support.is_some() {
            compiler.arg("--sdk-report").arg(&sdk);
        }
        let compiled = compiler.output().unwrap();
        assert!(
            compiled.status.success(),
            "{extension}: {}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        fs::remove_dir_all(&sources).unwrap();
        let native = Command::new(&binary)
            .env_clear()
            .current_dir(&directory)
            .output()
            .unwrap();
        assert_eq!(
            native.status.code(),
            oracle.status.code(),
            "{extension}: {}",
            String::from_utf8_lossy(&native.stderr)
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&native.stdout).unwrap(),
            serde_json::from_slice::<serde_json::Value>(&oracle.stdout).unwrap(),
            "{extension}"
        );
        assert_eq!(native.stderr, oracle.stderr);
        let report: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
        assert_reduced_payload(&report, &binary);
        assert_eq!(report["requested_support_profile"], profile);
        assert_eq!(report["bytecode_interpreter"], false);
        assert_eq!(report["js_source_frontend"], false);
        eprintln!(
            "Literal dynamic imports ({extension}, {profile}) matched Node after source removal: {}",
            binary.display()
        );
    }
}

fn write_captured_reference_fixture(directory: &Path, extension: &str) -> std::path::PathBuf {
    use std::fs;
    fs::create_dir_all(directory).unwrap();
    let entry = directory.join(format!("entry.{extension}"));
    fs::write(
        &entry,
        r#"
function exercise() {
  'use strict';
  const errors = [], effects = [];
  try { freshReference = (effects.push('rhs'), globalThis.freshReference = 5); }
  catch (error) { errors.push([error.name, error instanceof ReferenceError]); }
  const assigned = globalThis.freshReference;
  delete globalThis.freshReference;
  try { ({freshDefault = (effects.push('default'), globalThis.freshDefault = 6)} = {}); }
  catch (error) { errors.push([error.name, error instanceof ReferenceError]); }
  const initialized = globalThis.freshDefault;
  delete globalThis.freshDefault;
  const cause = {};
  let sameCause = false;
  try { freshAbrupt = (() => { effects.push('abrupt'); throw cause; })(); }
  catch (error) { sameCause = error === cause; }
  return {errors, effects, assigned, initialized, sameCause};
}
console.log(JSON.stringify(exercise()));
"#,
    )
    .unwrap();
    entry
}

fn captured_reference_expectation() -> serde_json::Value {
    serde_json::json!({"errors":[["ReferenceError",true],["ReferenceError",true]],
        "effects":["rhs","default","abrupt"],"assigned":5,"initialized":6,"sameCause":true})
}

fn qualify_captured_references(profile: &str, support: Option<String>) {
    use std::{fs, process::Command};
    let directory = std::env::temp_dir().join(format!(
        "quench captured reference native, {profile}-{}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    let sdk = directory.join("support.jsonl");
    if let Some(support) = &support {
        fs::write(&sdk, support).unwrap();
    }
    for extension in ["cjs", "cts", "mjs", "mts"] {
        let sources = directory.join(format!("{extension}-sources"));
        let entry = write_captured_reference_fixture(&sources, extension);
        let binary = directory.join(extension);
        let report = directory.join(format!("{extension}.json"));
        let mut compiler = Command::new(env!("CARGO_BIN_EXE_quench"));
        compiler
            .arg("compile")
            .arg(&entry)
            .arg("-o")
            .arg(&binary)
            .args(["--profile", profile])
            .arg("--report")
            .arg(&report);
        if support.is_some() {
            compiler.arg("--sdk-report").arg(&sdk);
        }
        let compiled = compiler.output().unwrap();
        assert!(
            compiled.status.success(),
            "{}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        fs::remove_dir_all(sources).unwrap();
        let actual = Command::new(&binary)
            .env_clear()
            .current_dir(&directory)
            .output()
            .unwrap();
        assert!(
            actual.status.success(),
            "{}",
            String::from_utf8_lossy(&actual.stderr)
        );
        assert!(
            actual.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&actual.stderr)
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&actual.stdout).unwrap(),
            captured_reference_expectation()
        );
        assert_reduced_payload(
            &serde_json::from_slice(&fs::read(report).unwrap()).unwrap(),
            &binary,
        );
        eprintln!(
            "Captured references ({extension}, {profile}) matched Test262 semantics after source removal: {}",
            binary.display()
        );
    }
}

fn qualify_literal_function_constructors(profile: &str, support: Option<String>) {
    use std::{fs, process::Command};
    let directory = std::env::temp_dir().join(format!(
        "quench function native, {profile}-{}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    let sdk = directory.join("support.jsonl");
    if let Some(support) = &support {
        fs::write(&sdk, support).unwrap();
    }
    for extension in ["cjs", "cts", "mjs", "mts"] {
        let sources = directory.join(extension);
        fs::create_dir(&sources).unwrap();
        let entry = sources.join(format!("entry.{extension}"));
        fs::write(&entry, r#"
            globalThis.answer = 40;
            async function exercise() {
                const first = Function('x', 'return answer + x;');
                const second = new Function('x', 'return answer + x;');
                const generator = (function*(){}).constructor('yield 42;');
                const async = (async function(){}).constructor('return 42;');
                const asyncGenerator = (async function*(){}).constructor('yield 42;');
                let syntax;
                try { Function('let invalid = ;'); } catch(error) { syntax = [error.name, error instanceof SyntaxError]; }
                if (false) Function('let uncalled = ;');
                let trace = '';
                const converted = Function({toString() { trace += 'p'; return 'x'; }},
                    {toString() { trace += 'b'; return 'return answer + x;'; }});
                const shadowed = (function(Function) { return Function('return answer + x;'); })(() => 7);
                console.log(JSON.stringify({value:first(2), converted:converted(2), trace,
                    fresh:first !== second && first.prototype !== second.prototype,
                    name:first.name, length:first.length, source:first.toString(),
                    generator:generator().next(), async:await async(), asyncGenerator:await asyncGenerator().next(),
                    syntax, shadowed}));
            }
            exercise();
        "#).unwrap();
        let oracle = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
            .arg(&entry)
            .output()
            .unwrap();
        assert!(
            oracle.status.success(),
            "{}",
            String::from_utf8_lossy(&oracle.stderr)
        );
        let binary = directory.join(format!("{extension}-native"));
        let report = directory.join(format!("{extension}.json"));
        let mut compiler = Command::new(env!("CARGO_BIN_EXE_quench"));
        compiler
            .arg("compile")
            .arg(&entry)
            .arg("-o")
            .arg(&binary)
            .args(["--profile", profile, "--static-source"])
            .arg("--report")
            .arg(&report);
        if support.is_some() {
            compiler.arg("--sdk-report").arg(&sdk);
        }
        let compiled = compiler.output().unwrap();
        assert!(
            compiled.status.success(),
            "{}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        fs::remove_dir_all(sources).unwrap();
        let native = Command::new(&binary)
            .env_clear()
            .current_dir(&directory)
            .output()
            .unwrap();
        assert_eq!(
            native.status.code(),
            oracle.status.code(),
            "{}",
            String::from_utf8_lossy(&native.stderr)
        );
        assert_eq!(native.stdout, oracle.stdout);
        assert_eq!(native.stderr, oracle.stderr);
        let report: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
        assert_eq!(report["deferred_syntax_errors"], 2);
        assert_eq!(report["source_support_selection"], "static");
        assert_eq!(report["requested_support_profile"], profile);
        assert_reduced_payload(&report, &binary);
        eprintln!(
            "Function constructors ({extension}, {profile}) matched Node after source removal: {}",
            binary.display()
        );
    }
}
