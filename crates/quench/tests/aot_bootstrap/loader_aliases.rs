//! AOT bootstrap tests: loader aliases.

use super::*;

#[test]
#[ignore = "explicit source-independent loader alias and resolve-only qualification"]
fn compile_command_preserves_scoped_loader_aliases_and_resolve_only_metadata() {
    use std::fs;
    let directory =
        std::env::temp_dir().join(format!("quench loader aliases, {}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let sdk = directory.join("support.jsonl");
    fs::write(&sdk, pinned_support_report()).unwrap();
    for extension in ["mjs", "mts", "cts"] {
        let sources = directory.join(extension);
        fs::create_dir(&sources).unwrap();
        let entry = sources.join(format!("entry.{extension}"));
        let source = loader_alias_source(extension, &sources);
        fs::write(&entry, source).unwrap();
        let oracle = run_loader_oracle(&entry);
        let binary = directory.join(format!("native-{extension}"));
        let report = directory.join(format!("{extension}.json"));
        compile_loader_alias(&entry, &sdk, &binary, &report);
        fs::remove_dir_all(&sources).unwrap();
        let native = run_loader_native(&binary, &directory);
        assert_loader_native_matches(&native, &oracle);
        let report: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
        assert_reduced_payload(&report, &binary);
        eprintln!(
            "Scoped loader aliases ({extension}) matched Node after source removal: {}",
            binary.display()
        );
    }
}

fn loader_alias_source(extension: &str, sources: &std::path::PathBuf) -> String {
    use std::fs;
    if extension == "cts" {
        "const fake = (() => () => 42) as unknown as typeof import('node:module').createRequire; const loader = fake('not a filename'); console.log(JSON.stringify({ value: loader('./not-installed'), kind: typeof loader }));".to_owned()
    } else {
        fs::write(sources.join("broken.cjs"), "let invalid = ;").unwrap();
        fs::write(
            sources.join("value.cjs"),
            "globalThis.effects = (globalThis.effects || 0) + 1; module.exports = { answer: 42 };",
        )
        .unwrap();
        fs::write(sources.join("dependency.cjs"), "const method = module && module.require; const copy = method; module.exports = copy.call(module, './value.cjs');").unwrap();
        let factory = if extension == "mts" {
            "(create as unknown as () => string)"
        } else {
            "create"
        };
        format!(
            r#"
                import {{ createRequire as create }} from 'node:module';
                const factory = {factory};
                let loader; loader = factory(import.meta.url);
                const copy = loader;
                const path = copy.resolve('./broken.cjs');
                const first = copy('./dependency.cjs');
                const second = copy('./dependency.cjs');
                console.log(JSON.stringify({{ answer: first.answer, same: first === second,
                    effects: globalThis.effects, path, kind: typeof copy }}));
            "#
        )
    }
}

fn run_loader_oracle(entry: &std::path::PathBuf) -> std::process::Output {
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

fn compile_loader_alias(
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
        .arg("--report")
        .arg(&report)
        .args(["--profile", "iteration", "--sdk-report"])
        .arg(&sdk)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{}",
        String::from_utf8_lossy(&compile.stderr)
    );
}

fn run_loader_native(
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

fn assert_loader_native_matches(native: &std::process::Output, oracle: &std::process::Output) {
    assert_eq!(
        native.status.code(),
        oracle.status.code(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(native.stdout, oracle.stdout);
    assert_eq!(native.stderr, oracle.stderr);
}
