//! AOT bootstrap tests: literal function constructors.

use super::*;

#[test]
fn graph_compiles_literal_function_inputs_and_defers_syntax_errors() {
    use std::fs;
    let directory =
        std::env::temp_dir().join(format!("quench-function-inputs-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    for extension in ["cjs", "cts", "mjs", "mts"] {
        let entry = directory.join(format!("entry.{extension}"));
        fs::write(
            &entry,
            r#"
            throw 'must not execute';
            Function('x', 'return x + 1;');
            new Function('x', 'return x + 1;');
            globalThis.Function('let invalid = ;');
            (function*(){}).constructor('yield 42;');
            (async function(){}).constructor('return 42;');
            (async function*(){}).constructor('yield 42;');
            Function(dynamicBody);
        "#,
        )
        .unwrap();
        let mut manifest = SourceManifest::default();
        manifest.add_module_graph(&entry).unwrap();
        assert_eq!(
            manifest
                .units()
                .filter(|key| key.is_function_constructor())
                .count(),
            5
        );
        let compiled = manifest.compile().unwrap();
        assert_eq!(compiled.units.len(), 5);
        assert_eq!(compiled.syntax_errors.len(), 1);
        assert!(compiled.syntax_errors[0].key.is_function_constructor());
        assert!(!compiled.syntax_errors[0].message.is_empty());
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn constructor_alias_discovery_uses_values_without_type_assertion_proofs() {
    use std::fs;
    let directory = std::env::temp_dir().join(format!(
        "quench-constructor-type-facts-{}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    for extension in ["cts", "mts"] {
        let entry = directory.join(format!("entry.{extension}"));
        fs::write(
            &entry,
            r#"
            const actual: unknown = Function;
            const casted = actual as unknown as (source: string) => number;
            casted('return "text";');
            const fake = ((source: string) => 7) as unknown as FunctionConstructor;
            fake('let invalid = ;');
        "#,
        )
        .unwrap();
        let mut manifest = SourceManifest::default();
        manifest.add_module_graph(&entry).unwrap();
        let requests = manifest
            .units()
            .filter(|key| key.is_function_constructor())
            .collect::<Vec<_>>();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].parts().last(), Some("return \"text\";"));
        let compiled = manifest.compile().unwrap();
        assert_eq!(compiled.units.len(), 2);
        assert!(compiled.syntax_errors.is_empty());
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
#[ignore = "explicit source-deleted native Function constructor qualification"]
fn compile_command_preserves_literal_function_constructors() {
    qualify_literal_function_constructors("iteration", Some(pinned_support_report()));
}

#[test]
#[ignore = "explicit release source-deleted native Function constructor qualification"]
fn release_compile_command_preserves_literal_function_constructors() {
    qualify_literal_function_constructors("release", None);
}

#[test]
#[ignore = "explicit source-deleted runtime Function constructor qualification"]
fn compile_command_selects_dynamic_function_without_eval() {
    use std::fs;
    let directory = std::env::temp_dir().join(format!(
        "quench dynamic constructors, {}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    let sdk = std::env::var_os("QUENCH_NATIVE_DYNAMIC_BUILD_REPORT")
        .expect("hybrid Cargo artifact report");
    for extension in ["cjs", "cts"] {
        let sources = directory.join(extension);
        fs::create_dir(&sources).unwrap();
        let entry = sources.join(format!("entry.{extension}"));
        let source = dynamic_source_for(extension);
        write_dynamic_entry(&entry, source);
        let expected = run_expected_dynamic(&entry);
        let binary = directory.join(format!("native-{extension}"));
        let report = directory.join(format!("{extension}.json"));
        compile_dynamic_entry(&entry, &sdk, &binary, &report);
        fs::remove_dir_all(&sources).unwrap();
        assert_dynamic_native_matches(&binary, &directory, &expected);
        let report: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
        assert_dynamic_report(&report, &binary);
    }
}

fn write_dynamic_entry(entry: &std::path::PathBuf, source: &str) {
    use std::fs;
    fs::write(&entry, format!(r#"
            const input = {source};
            const body = input.body;
            const Alias = Function;
            const Generator = (function*() {{}}).constructor;
            const Async = (async function() {{}}).constructor;
            const AsyncGenerator = (async function*() {{}}).constructor;
            const first = Alias('x', body);
            const second = new Function('x', body);
            const generated = Generator('x', input.generator);
            const asyncFn = Async('x', body);
            const asyncGenerator = AsyncGenerator('x', input.generator);
            async function main() {{ console.log(JSON.stringify([first(40), second(40), typeof body,
                first !== second, generated(40).next(), await asyncFn(40), await asyncGenerator(40).next()])); }}
            main();
        "#)).unwrap();
}

fn run_dynamic_constructor(command: &mut std::process::Command) -> std::process::Output {
    use std::{io::Write, process::Stdio};
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"body":"return x + 2;","generator":"yield x + 2;"}"#)
        .unwrap();
    child.wait_with_output().unwrap()
}

fn dynamic_source_for(extension: &str) -> &'static str {
    let source = if extension == "cts" {
        "(JSON.parse(require('node:fs').readFileSync(0, 'utf8')) as unknown as { body: number, generator: number })"
    } else {
        "JSON.parse(require('node:fs').readFileSync(0, 'utf8'))"
    };
    source
}

fn run_expected_dynamic(entry: &std::path::PathBuf) -> std::process::Output {
    use std::process::Command;
    let expected = run_dynamic_constructor(
        Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into())).arg(&entry),
    );
    assert!(
        expected.status.success(),
        "{}",
        String::from_utf8_lossy(&expected.stderr)
    );
    expected
}

fn compile_dynamic_entry(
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

fn assert_dynamic_native_matches(
    binary: &std::path::PathBuf,
    directory: &std::path::PathBuf,
    expected: &std::process::Output,
) {
    use std::process::Command;
    let actual = run_dynamic_constructor(Command::new(&binary).env_clear().current_dir(&directory));
    assert_eq!(
        actual.status.code(),
        expected.status.code(),
        "{}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(actual.stdout, expected.stdout);
    assert_eq!(actual.stderr, expected.stderr);
}

fn assert_dynamic_report(report: &serde_json::Value, binary: &std::path::PathBuf) {
    assert!(report["dynamic_eval_sites"].as_array().unwrap().is_empty());
    assert!(
        !report["dynamic_function_sites"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(report["source_support_selection"], "automatic");
    assert_eq!(report["execution_mode"], "native_with_dynamic_source");
    assert_reduced_payload(&report, &binary);
}
