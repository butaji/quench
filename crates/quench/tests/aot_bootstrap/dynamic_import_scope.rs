//! AOT bootstrap tests: dynamic import scope.

use super::*;

#[test]
fn commonjs_graph_keeps_cycles_json_dynamic_edges_and_original_bytes() {
    use quench::aot::GraphRequirement;
    use std::fs;
    let directory =
        std::env::temp_dir().join(format!("quench-native-graph-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let entry = directory.join("entry.cts");
    let text = "\u{feff}require('./dep'); require('./data.json'); const load = require; load('unknown'); load(process.argv[2]); const x: number = 42; console.error(x); throw x;";
    fs::write(&entry, text).unwrap();
    fs::write(
        directory.join("dep.js"),
        "#!/usr/bin/env node\nrequire('./entry.cts'); module.exports = require('node:path');",
    )
    .unwrap();
    fs::write(directory.join("data.json"), "{\"answer\":42}").unwrap();
    let mut manifest = SourceManifest::default();
    let graph = manifest.add_module_graph(&entry).unwrap();
    assert_eq!(graph.files.len(), 3);
    assert_eq!(manifest.units().len(), 2);
    assert_eq!(
        graph.files[&entry.canonicalize().unwrap()].bytes.as_ref(),
        text.as_bytes()
    );
    assert!(graph.builtins.contains("node:path"));
    assert!(graph.builtins.contains("node:console"));
    assert!(
        graph
            .requirements
            .iter()
            .any(|edge| matches!(edge, GraphRequirement::DynamicRequire { .. }))
    );
    assert!(graph.requirements.iter().any(|edge| matches!(edge, GraphRequirement::Unresolved { specifier, .. } if specifier == "unknown")));
    assert_eq!(manifest.compile().unwrap().units.len(), 2);
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn literal_dynamic_imports_close_graph_without_evaluating_modules() {
    use std::fs;
    let directory =
        std::env::temp_dir().join(format!("quench literal imports, {}", std::process::id()));
    for extension in ["cjs", "cts", "mjs", "mts"] {
        let entry = write_literal_import_fixture(&directory.join(extension), extension);
        compile_literal_graph(&entry);
        let oracle = run_literal_oracle(&entry);
        assert_literal_jit_modes(&entry, &oracle, extension);
    }
    fs::remove_dir_all(directory).unwrap();
}

fn compile_literal_graph(entry: &std::path::PathBuf) {
    let mut manifest = SourceManifest::default();
    let graph = manifest.add_module_graph(&entry).unwrap();
    assert!(graph.requirements.is_empty(), "{:?}", graph.requirements);
    assert_eq!(graph.files.len(), 8);
    assert!(
        manifest
            .assets()
            .imports
            .keys()
            .any(|(_, specifier)| specifier == "./uncalled.mjs")
    );
    manifest.compile().unwrap();
}

fn run_literal_oracle(entry: &std::path::PathBuf) -> std::process::Output {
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

fn assert_literal_jit_modes(
    entry: &std::path::PathBuf,
    oracle: &std::process::Output,
    extension: &str,
) {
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
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&actual.stdout).unwrap(),
            serde_json::from_slice::<serde_json::Value>(&oracle.stdout).unwrap(),
            "{extension} jit={jit}"
        );
        assert_eq!(actual.stderr, oracle.stderr);
    }
}

#[test]
fn shadow_realm_dynamic_imports_keep_the_requesting_realm() {
    use std::fs;
    let directory =
        std::env::temp_dir().join(format!("quench import realm, {}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let dependency = directory.join("dep.mjs");
    fs::write(
        &dependency,
        "export function read() { return globalThis.marker; }\n",
    )
    .unwrap();
    let specifier = url::Url::from_file_path(&dependency).unwrap().to_string();
    let entry = directory.join("entry.mjs");
    fs::write(
        &entry,
        format!(
            r#"
        globalThis.marker = 'outer';
        const realm = new ShadowRealm();
        realm.evaluate("globalThis.marker = 'inner'");
        realm.importValue({}, 'read').then(read => console.log(read()));
    "#,
            serde_json::to_string(&specifier).unwrap()
        ),
    )
    .unwrap();
    let oracle = run_shadow_oracle(&entry);
    assert_eq!(oracle.stdout, b"inner\n");
    assert_shadow_jit_modes(&entry, &oracle);
    fs::remove_dir_all(directory).unwrap();
}

fn run_shadow_oracle(entry: &std::path::PathBuf) -> std::process::Output {
    use std::process::Command;
    let oracle = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
        .arg("--harmony-shadow-realm")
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

fn assert_shadow_jit_modes(entry: &std::path::PathBuf, oracle: &std::process::Output) {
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
        assert_eq!(actual.stdout, oracle.stdout, "jit={jit}");
        assert_eq!(actual.stderr, oracle.stderr);
    }
}

#[test]
fn computed_dynamic_imports_keep_explicit_compile_requirements() {
    use std::fs;
    let directory =
        std::env::temp_dir().join(format!("quench computed imports, {}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let entry = directory.join("entry.cjs");
    fs::write(&entry, "import(process.argv[2]);").unwrap();
    let graph = SourceManifest::default().add_module_graph(&entry).unwrap();
    assert!(matches!(
        graph.requirements.as_slice(),
        [quench::aot::GraphRequirement::DynamicImport { .. }]
    ));
    fs::write(&entry, "import('./missing.mjs');").unwrap();
    let graph = SourceManifest::default().add_module_graph(&entry).unwrap();
    assert!(matches!(
        graph.requirements.as_slice(),
        [quench::aot::GraphRequirement::Unresolved { .. }]
    ));
    let typed = directory.join("typed.cts");
    fs::write(
        &typed,
        "const specifier: './dep.mts' = process.argv[2] as './dep.mts'; import(specifier);",
    )
    .unwrap();
    let graph = SourceManifest::default().add_module_graph(&typed).unwrap();
    assert!(matches!(
        graph.requirements.as_slice(),
        [quench::aot::GraphRequirement::DynamicImport { .. }]
    ));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
#[ignore = "explicit source-deleted native image with interpreter/JIT dynamic-source qualification"]
fn compile_command_preserves_dynamic_source_scope_coercion_and_jobs() {
    use std::fs;
    let directory =
        std::env::temp_dir().join(format!("quench dynamic sources, {}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let sdk = std::env::var_os("QUENCH_NATIVE_DYNAMIC_BUILD_REPORT")
        .expect("hybrid Cargo artifact report");
    let input = br#"{"eval":"local + 2","parameters":"x","body":"return x + 2;","generator":"yield x + 2;"}"#;
    let syntax = br#"{"eval":"let invalid = ;","parameters":"x","body":"return x + 2;","generator":"yield x + 2;"}"#;
    for extension in ["cjs", "cts", "mjs", "mts"] {
        let sources = directory.join(extension);
        fs::create_dir(&sources).unwrap();
        let entry = sources.join(format!("entry.{extension}"));
        let (prefix, call) = scope_prefix_and_call(extension);
        let source = dynamic_scope_source(prefix, call);
        fs::write(&entry, source).unwrap();
        let oracle = run_dynamic_scope_oracles(&entry, [input.as_slice(), syntax.as_slice()]);
        let binary = directory.join(format!("native-{extension}"));
        let report = directory.join(format!("{extension}.json"));
        compile_dynamic_scope_entry(&entry, &sdk, &binary, &report);
        fs::remove_dir_all(&sources).unwrap();
        for (input, expected) in [input.as_slice(), syntax.as_slice()]
            .into_iter()
            .zip(oracle)
        {
            assert_dynamic_scope_native(&binary, &directory, extension, input, expected);
        }
        assert_dynamic_scope_report(report, &binary);
        eprintln!(
            "dynamic sources ({extension}) matched Node after source removal: {}",
            binary.display()
        );
    }
}

fn scope_prefix_and_call(extension: &str) -> (&'static str, &'static str) {
    let module = matches!(extension, "mjs" | "mts");
    let typed = matches!(extension, "cts" | "mts");
    let prefix = if module {
        "import * as fs from 'node:fs';"
    } else {
        "const fs = require('node:fs');"
    };
    let call = if typed {
        "(fn as (x: string) => string)(40 as unknown as string)"
    } else {
        "fn(40)"
    };
    (prefix, call)
}

fn run_dynamic_scope(command: &mut std::process::Command, input: &[u8]) -> std::process::Output {
    use std::{io::Write, process::Stdio};
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

fn run_dynamic_scope_oracles(
    entry: &std::path::PathBuf,
    inputs: [&[u8]; 2],
) -> [std::process::Output; 2] {
    use std::process::Command;
    inputs.map(|input| {
        let mut command =
            Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()));
        command.arg(&entry);
        let output = run_dynamic_scope(&mut command, input);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        output
    })
}

fn dynamic_scope_source(prefix: &str, call: &str) -> String {
    format!(
        r#"
            {prefix}
            const input = JSON.parse(fs.readFileSync(0, 'utf8'));
            const local = 40;
            let evaluated;
            try {{ evaluated = eval(input.eval); }}
            catch (error) {{ evaluated = [error.name, error instanceof SyntaxError]; }}
            const Kind = (function() {{}}).constructor;
            const trace = [];
            const fn = Kind({{toString() {{ trace.push('parameter'); return input.parameters; }}}},
                {{toString() {{ trace.push('body'); return input.body; }}}});
            const value = {call};
            const first = fn;
            const second = Kind(input.parameters, input.body);
            const indirect = (0, eval)(['typeof', 'local'].join(' '));
            Promise.resolve().then(async () => {{
                const Async = (async function() {{}}).constructor;
                const Generator = (function*() {{}}).constructor;
                const AsyncGenerator = (async function*() {{}}).constructor;
                console.log(JSON.stringify({{evaluated, value, type:typeof value, trace, indirect,
                    fresh:first !== second && first.prototype !== second.prototype,
                    length:Object.getOwnPropertyDescriptor(fn, 'length'),
                    asyncValue:await Async(input.parameters, input.body)(40),
                    generator:Generator(input.parameters, input.generator)(40).next(),
                    asyncGenerator:await AsyncGenerator(input.parameters, input.generator)(40).next()}}));
            }});
        "#
    )
}

fn compile_dynamic_scope_entry(
    entry: &std::path::PathBuf,
    sdk: &std::ffi::OsString,
    binary: &std::path::PathBuf,
    report: &std::path::PathBuf,
) {
    use std::process::Command;
    let compiled = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg("compile")
        .arg(&entry)
        .arg("-o")
        .arg(&binary)
        .args(["--profile", "iteration"])
        .arg("--sdk-report")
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

fn assert_dynamic_scope_native(
    binary: &std::path::PathBuf,
    directory: &std::path::PathBuf,
    extension: &str,
    input: &[u8],
    expected: std::process::Output,
) {
    use std::process::Command;
    let actual = run_dynamic_scope(
        Command::new(&binary).env_clear().current_dir(&directory),
        input,
    );
    assert_eq!(
        actual.status.code(),
        expected.status.code(),
        "{}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(actual.stdout, expected.stdout, "{extension}");
    assert_eq!(actual.stderr, expected.stderr, "{extension}");
}

fn assert_dynamic_scope_report(report: std::path::PathBuf, binary: &std::path::PathBuf) {
    use std::fs;
    let report: serde_json::Value = serde_json::from_slice(&fs::read(&report).unwrap()).unwrap();
    assert_eq!(report["execution_mode"], "native_with_dynamic_source");
    assert!(!report["dynamic_eval_sites"].as_array().unwrap().is_empty());
    for capability in [
        "source_compilation",
        "js_source_frontend",
        "bytecode_interpreter",
        "jit",
    ] {
        assert_eq!(report[capability], true, "{capability}");
    }
    assert_eq!(report["support_artifacts"]["dynamic_source"], true);
    assert_reduced_payload(&report, &binary);
}
