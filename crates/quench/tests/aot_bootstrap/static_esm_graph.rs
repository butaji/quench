//! AOT bootstrap tests: static esm graph.

use super::*;

#[test]
#[ignore = "explicit pooled source identity and reflection qualification"]
fn compile_command_preserves_pooled_source_reflection() {
    use std::{fs, process::Command};
    let directory =
        std::env::temp_dir().join(format!("quench pooled sources, {}", std::process::id()));
    let sources = directory.join("sources");
    fs::create_dir_all(&sources).unwrap();
    let entry = sources.join("entry.cjs");
    fs::write(&entry, "\u{feff}const fn = require('./dep.cjs');\r\nconsole.log(JSON.stringify({text:fn.toString(),name:fn.name,length:fn.length,value:fn('x'),json:require('./data.json')}));\r\n").unwrap();
    fs::write(sources.join("dep.cjs"), "#!/usr/bin/env node\r\nmodule.exports = function λ(value) { /* 🦀 */\r\n  return value + 'λ';\r\n};\r\n").unwrap();
    fs::write(sources.join("data.json"), "\u{feff}{\"λ\":\"🦀\"}\r\n").unwrap();
    let oracle = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
        .arg(&entry)
        .output()
        .unwrap();
    assert!(
        oracle.status.success(),
        "{}",
        String::from_utf8_lossy(&oracle.stderr)
    );
    let sdk = directory.join("support.jsonl");
    fs::write(&sdk, pinned_support_report()).unwrap();
    let binary = directory.join("program");
    let compiled = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg("compile")
        .arg(&entry)
        .arg("-o")
        .arg(&binary)
        .args(["--profile", "iteration", "--sdk-report"])
        .arg(sdk)
        .output()
        .unwrap();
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
    eprintln!(
        "Pooled UTF-8, BOM, CRLF, function reflection and JSON matched Node after source removal: {}",
        binary.display()
    );
}

#[test]
#[ignore = "explicit source-deleted typed field region qualification"]
fn compile_command_preserves_typed_field_regions() {
    use std::fs;
    let source = include_str!("../../../quench-runtime/tests/fixtures/aot-field-regions.js");
    let directory =
        std::env::temp_dir().join(format!("quench-typed-fields-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let oracle_source = directory.join("oracle.cjs");
    fs::write(&oracle_source, source).unwrap();
    let oracle = run_field_region_oracle(&oracle_source);
    fs::remove_file(oracle_source).unwrap();
    let sdk = directory.join("support.jsonl");
    fs::write(&sdk, pinned_support_report()).unwrap();
    for extension in ["cjs", "cts"] {
        let sources = directory.join(format!("sources-{extension}"));
        fs::create_dir(&sources).unwrap();
        let entry = sources.join(format!("entry.{extension}"));
        let guest = if extension == "cts" {
            source.replace(
                "function calc(o)",
                "function calc(o: {left:number,right:number}): number",
            )
        } else {
            source.to_owned()
        };
        fs::write(&entry, guest).unwrap();
        let binary = directory.join(format!("fields-{extension}"));
        let report = directory.join(format!("fields-{extension}.json"));
        compile_field_region_guest(&entry, &sdk, &binary, &report);
        fs::remove_dir_all(sources).unwrap();
        let native = run_field_region_binary(&binary, &directory);
        assert_native_matches_oracle(&native, &oracle, extension);
        let report: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
        assert_field_region_report(&report);
        assert_reduced_payload(&report, &binary);
    }
    fs::remove_dir_all(directory).unwrap();
}

fn run_field_region_oracle(oracle_source: &std::path::PathBuf) -> std::process::Output {
    use std::process::Command;
    let oracle = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
        .arg(&oracle_source)
        .output()
        .unwrap();
    assert!(
        oracle.status.success(),
        "{}",
        String::from_utf8_lossy(&oracle.stderr)
    );
    oracle
}

fn compile_field_region_guest(
    entry: &std::path::PathBuf,
    sdk: &std::path::PathBuf,
    binary: &std::path::PathBuf,
    report: &std::path::PathBuf,
) {
    use std::process::Command;
    let compiled = Command::new(env!("CARGO_BIN_EXE_quench"))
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
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
}

fn run_field_region_binary(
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

fn assert_native_matches_oracle(
    native: &std::process::Output,
    oracle: &std::process::Output,
    extension: &str,
) {
    assert_eq!(
        native.status.code(),
        oracle.status.code(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(native.stdout, oracle.stdout, "{extension}");
    assert_eq!(native.stderr, oracle.stderr, "{extension}");
}

fn assert_field_region_report(report: &serde_json::Value) {
    assert_eq!(report["execution_mode"], "native_only");
    for capability in [
        "source_compilation",
        "js_source_frontend",
        "bytecode_interpreter",
        "jit",
    ] {
        assert_eq!(report[capability], false, "{capability}");
    }
}

#[test]
fn static_esm_graph_freezes_node_resolution_facades_and_opaque_url_identities() {
    use std::fs;
    let directory = std::env::temp_dir().join(format!("quench-esm-graph-{}", std::process::id()));
    let entry = write_static_esm_fixture(&directory);
    let mut manifest = SourceManifest::default();
    let graph = manifest.add_module_graph(&entry).unwrap();
    assert!(graph.requirements.is_empty(), "{:?}", graph.requirements);
    assert_eq!(graph.files.len(), 5);
    let assets = manifest.assets();
    let root = entry.canonicalize().unwrap().to_string_lossy().into_owned();
    assert_eq!(
        assets.imports[&(root.clone(), "fs".into())],
        assets.imports[&(root.clone(), "node:fs".into())]
    );
    assert_ne!(
        assets.imports[&(root.clone(), "./instance.mjs?tag=/../one".into())],
        assets.imports[&(root, "./instance.mjs?tag=/../two".into())]
    );
    assert_eq!(
        assets
            .modules
            .keys()
            .filter(|name| name.as_str() == "node:quench-builtin/fs")
            .count(),
        1
    );
    manifest.compile().unwrap();
    fs::remove_dir_all(directory).unwrap();
}

#[test]
#[ignore = "explicit source-independent static ESM compile/link qualification"]
fn compile_command_preserves_static_esm_graph_after_source_removal() {
    use std::{fs, process::Command};
    let directory =
        std::env::temp_dir().join(format!("quench esm sources, {}", std::process::id()));
    let sources = directory.join("sources");
    let entry = write_static_esm_fixture(&sources);
    let oracle = run_static_oracle(&entry);
    let sdk = directory.join("support.jsonl");
    fs::write(&sdk, pinned_support_report()).unwrap();
    let binary = directory.join("program");
    let report = directory.join("report.json");
    compile_static_entry(&entry, &sdk, &binary, &report);
    fs::remove_dir_all(&sources).unwrap();
    let native = Command::new(&binary)
        .env_clear()
        .current_dir(&directory)
        .output()
        .unwrap();
    assert_static_native_matches(&native, &oracle);
    let report: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    assert_reduced_payload(&report, &binary);
    assert!(report["archived_module_sources"].as_u64().unwrap() > 0);
    assert!(report["static_import_resolutions"].as_u64().unwrap() > 0);
    assert_eq!(report["bytecode_interpreter"], false);
    assert_eq!(report["js_source_frontend"], false);
    eprintln!(
        "Static ESM cycles/live bindings/TLA/CJS/JSON/builtin aliases/URL identities matched Node after source removal: {}",
        binary.display()
    );
}

fn run_static_oracle(entry: &std::path::PathBuf) -> std::process::Output {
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

fn assert_static_native_matches(native: &std::process::Output, oracle: &std::process::Output) {
    assert_eq!(
        native.status.code(),
        oracle.status.code(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(native.stdout, oracle.stdout);
    assert_eq!(native.stderr, oracle.stderr);
}

fn compile_static_entry(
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
#[ignore = "explicit closed literal-import graph compile/link/native qualification"]
fn compile_command_preserves_literal_import_graphs() {
    qualify_literal_import_graphs("iteration", Some(pinned_support_report()));
}

#[test]
#[ignore = "explicit release closed literal-import graph compile/link/native qualification"]
fn release_compile_command_preserves_literal_import_graphs() {
    qualify_literal_import_graphs("release", None);
}
