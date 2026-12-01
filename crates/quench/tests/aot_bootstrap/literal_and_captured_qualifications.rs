//! AOT bootstrap fixtures: literal and captured qualifications.

use super::*;

const LITERAL_IMPORT_SOURCE: &str = r#"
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

pub(super) fn write_literal_import_fixture(
    directory: &Path,
    extension: &str,
) -> std::path::PathBuf {
    use std::fs;
    fs::create_dir_all(directory).unwrap();
    let entry = directory.join(format!("entry.{extension}"));
    let source = LITERAL_IMPORT_SOURCE;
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

pub(super) fn qualify_literal_import_graphs(profile: &str, support: Option<String>) {
    use std::fs;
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
        let oracle = run_literal_import_oracle(&entry);
        let binary = directory.join(extension);
        let report = directory.join(format!("{extension}.json"));
        compile_literal_import_entry(&entry, &sdk, &binary, &report, &support, profile, extension);
        fs::remove_dir_all(&sources).unwrap();
        let native = run_literal_import_native(&binary, &directory);
        assert_literal_import_matches(&native, &oracle, extension);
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

fn run_literal_import_oracle(entry: &std::path::PathBuf) -> std::process::Output {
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

fn run_literal_import_native(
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

fn compile_literal_import_entry(
    entry: &std::path::PathBuf,
    sdk: &std::path::PathBuf,
    binary: &std::path::PathBuf,
    report: &std::path::PathBuf,
    support: &Option<String>,
    profile: &str,
    extension: &str,
) {
    use std::process::Command;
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
}

fn assert_literal_import_matches(
    native: &std::process::Output,
    oracle: &std::process::Output,
    extension: &str,
) {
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
}

pub(super) fn write_captured_reference_fixture(
    directory: &Path,
    extension: &str,
) -> std::path::PathBuf {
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

pub(super) fn captured_reference_expectation() -> serde_json::Value {
    serde_json::json!({"errors":[["ReferenceError",true],["ReferenceError",true]],
        "effects":["rhs","default","abrupt"],"assigned":5,"initialized":6,"sameCause":true})
}

pub(super) fn qualify_captured_references(profile: &str, support: Option<String>) {
    use std::fs;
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
        compile_captured_entry(&entry, &sdk, &binary, &report, &support, profile);
        fs::remove_dir_all(sources).unwrap();
        let actual = run_captured_native(&binary, &directory);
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

fn run_captured_native(
    binary: &std::path::PathBuf,
    directory: &std::path::PathBuf,
) -> std::process::Output {
    use std::process::Command;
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
    actual
}

fn compile_captured_entry(
    entry: &std::path::PathBuf,
    sdk: &std::path::PathBuf,
    binary: &std::path::PathBuf,
    report: &std::path::PathBuf,
    support: &Option<String>,
    profile: &str,
) {
    use std::process::Command;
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
}

pub(super) fn qualify_literal_function_constructors(profile: &str, support: Option<String>) {
    use std::fs;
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
        write_function_entry(&entry);
        let oracle = run_function_oracle(&entry);
        let binary = directory.join(format!("{extension}-native"));
        let report = directory.join(format!("{extension}.json"));
        compile_function_entry(&entry, &sdk, &binary, &report, &support, profile);
        fs::remove_dir_all(sources).unwrap();
        let native = run_function_native(&binary, &directory);
        assert_function_native_matches(&native, &oracle);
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

fn run_function_oracle(entry: &std::path::PathBuf) -> std::process::Output {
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

fn run_function_native(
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

fn compile_function_entry(
    entry: &std::path::PathBuf,
    sdk: &std::path::PathBuf,
    binary: &std::path::PathBuf,
    report: &std::path::PathBuf,
    support: &Option<String>,
    profile: &str,
) {
    use std::process::Command;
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
}

fn assert_function_native_matches(native: &std::process::Output, oracle: &std::process::Output) {
    assert_eq!(
        native.status.code(),
        oracle.status.code(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(native.stdout, oracle.stdout);
    assert_eq!(native.stderr, oracle.stderr);
}

fn write_function_entry(entry: &std::path::PathBuf) {
    use std::fs;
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
}
