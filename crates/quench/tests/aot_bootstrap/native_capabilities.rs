//! AOT bootstrap tests: native capabilities.

use super::*;

/// The `source` text of `native_bootstrap_keeps_process_inputs_fresh_after_source_removal`.
const NATIVE_BOOTSTRAP_KEEPS_PROCESS_INPUTS_FRESH_AFTER_SOURCE_REMOVAL_SOURCE: &str = r#"
const descriptor = Object.getOwnPropertyDescriptor(process, 'argv');
console.log(JSON.stringify({argv: process.argv.slice(1), pid: process.pid, ppid: process.ppid,
  cwd: process.cwd(), marker: process.env.QUENCH_BOOTSTRAP_TEST_MARKER, gc: typeof globalThis.gc,
  execPath: process.execPath, now: Date.now(), origin: performance.timeOrigin,
  attributes: [descriptor.writable, descriptor.enumerable, descriptor.configurable],
  paths: require('node:module').globalPaths}));
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Configuration {
    Neutral,
    Home,
    Options,
}
const CONFIGURATIONS: [Configuration; 3] = [
    Configuration::Neutral,
    Configuration::Home,
    Configuration::Options,
];

#[test]
#[ignore = "explicit release SDK qualification of native bootstrap fresh inputs and configuration fallback"]
fn native_bootstrap_keeps_process_inputs_fresh_after_source_removal() {
    use std::fs;
    let directory = std::env::temp_dir().join(format!(
        "quench-native-bootstrap-inputs-{}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    let directory = directory.canonicalize().unwrap();
    let cwd = directory.join("different-cwd");
    fs::create_dir(&cwd).unwrap();
    let sdk = directory.join("sdk.jsonl");
    fs::write(&sdk, pinned_support_report()).unwrap();
    let source = NATIVE_BOOTSTRAP_KEEPS_PROCESS_INPUTS_FRESH_AFTER_SOURCE_REMOVAL_SOURCE;
    let oracle = std::env::var_os("QUENCH_NODE_ORACLE").unwrap_or_else(|| "node".into());
    for extension in ["cjs", "cts"] {
        let entry = directory.join(format!("entry.{extension}"));
        write_bootstrap_entry(&entry, extension, source);
        let expected = CONFIGURATIONS.map(|configuration| {
            run_native_bootstrap(
                Path::new(&oracle),
                Some(&entry),
                configuration,
                &cwd,
                &directory,
            )
        });
        let binary = directory.join(format!("native-{extension}"));
        let report = directory.join(format!("native-{extension}.json"));
        compile_bootstrap_entry(&entry, &sdk, &binary, &report);
        let report: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
        assert_eq!(report["bootstrap"]["status"], "prepared");
        fs::remove_file(&entry).unwrap();
        assert_bootstrap_matches(&binary, &cwd, &directory, expected, extension);
    }
    fs::remove_dir_all(directory).unwrap();
}

#[cfg(unix)]
#[test]
#[ignore = "explicit native dynamic-interface and Node-API runtime-loading qualification"]
fn compile_command_preserves_runtime_loaded_node_api() {
    qualify_runtime_loaded_node_api("iteration", Some(pinned_support_report()));
}

#[cfg(unix)]
#[test]
#[ignore = "explicit release native dynamic-interface and Node-API runtime-loading qualification"]
fn release_compile_command_preserves_runtime_loaded_node_api() {
    qualify_runtime_loaded_node_api("release", None);
}

#[test]
#[ignore = "explicit native completion compile/link qualification"]
fn compile_command_rejects_guest_caught_native_capability_errors() {
    use std::fs;
    let directory =
        std::env::temp_dir().join(format!("quench native completion, {}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let sdk = directory.join("support.jsonl");
    fs::write(&sdk, pinned_support_report()).unwrap();
    let entry = directory.join("entry.cjs");
    write_capability_entry(&entry);
    let binary = directory.join("native");
    compile_capability_entry(&entry, &sdk, &binary);
    for mode in ["ordinary", "syntax", "sync", "job", "exit"] {
        assert_capability_mode(&entry, &binary, mode);
    }
    fs::remove_dir_all(directory).unwrap();
}

fn write_capability_entry(entry: &std::path::PathBuf) {
    use std::fs;
    fs::write(&entry, r#"
        const mode = process.argv[2];
        const body = process.argv[3];
        function dynamic() { try { Function(body); } catch (_) {} }
        if (mode === 'sync') dynamic();
        if (mode === 'job') Promise.resolve().then(dynamic);
        if (mode === 'exit') process.on('exit', dynamic);
        if (mode === 'ordinary') {
            try { null.member; } catch (error) { if (!(error instanceof TypeError)) throw error; }
        }
        if (mode === 'syntax') {
            try { Function('let invalid = ;'); } catch (error) { if (!(error instanceof SyntaxError)) throw error; }
        }
        console.log('completed');
    "#).unwrap();
}

fn compile_capability_entry(
    entry: &std::path::PathBuf,
    sdk: &std::path::PathBuf,
    binary: &std::path::PathBuf,
) {
    use std::process::Command;
    let compiled = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg("compile")
        .arg("--engine-fallback")
        .arg(&entry)
        .arg("-o")
        .arg(&binary)
        .arg("--sdk-report")
        .arg(&sdk)
        .args(["--profile", "iteration", "--static-source"])
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
}

fn assert_capability_mode(entry: &std::path::PathBuf, binary: &std::path::PathBuf, mode: &str) {
    use std::process::Command;
    let oracle = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
        .arg(&entry)
        .args([mode, "return 42;"])
        .output()
        .unwrap();
    assert!(
        oracle.status.success(),
        "{}",
        String::from_utf8_lossy(&oracle.stderr)
    );
    assert!(oracle.stderr.is_empty());
    let native = Command::new(&binary)
        .args([mode, "return 42;"])
        .output()
        .unwrap();
    assert_eq!(native.stdout, oracle.stdout, "{mode}");
    if matches!(mode, "ordinary" | "syntax") {
        assert_eq!(native.status.code(), oracle.status.code(), "{mode}");
        assert_eq!(native.stderr, oracle.stderr, "{mode}");
    } else {
        assert!(
            !native.status.success(),
            "caught capability rejection was hidden: {mode}"
        );
        assert!(
            String::from_utf8_lossy(&native.stderr)
                .contains("native AOT execution rejected 1 unsupported operation"),
            "{mode}: {}",
            String::from_utf8_lossy(&native.stderr)
        );
    }
}

fn run_native_bootstrap(
    binary: &Path,
    script: Option<&Path>,
    configuration: Configuration,
    cwd: &Path,
    directory: &Path,
) -> serde_json::Value {
    use std::process::Stdio;
    let mut command = native_bootstrap_command(binary, script, configuration, cwd, directory);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let before = unix_millis_now();
    let child = command.spawn().unwrap();
    let pid = child.id();
    let output = child.wait_with_output().unwrap();
    let after = unix_millis_now();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_bootstrap_process_identity(&value, pid, before, after);
    assert_bootstrap_gc_and_paths(&mut value, configuration);
    for key in ["pid", "ppid", "now", "origin", "execPath"] {
        value.as_object_mut().unwrap().remove(key);
    }
    value
}

fn native_bootstrap_command(
    binary: &Path,
    script: Option<&Path>,
    configuration: Configuration,
    cwd: &Path,
    directory: &Path,
) -> std::process::Command {
    use std::process::Command;
    let mut command = Command::new(binary);
    command
        .env_clear()
        .env("TZ", "UTC")
        .env("QUENCH_BOOTSTRAP_TEST_MARKER", "fresh-runtime-value")
        .current_dir(&cwd);
    if configuration != Configuration::Neutral {
        command.env("HOME", directory.join("runtime-home"));
    }
    if configuration == Configuration::Options {
        command.env("NODE_OPTIONS", "--expose-gc --no-warnings");
    }
    if let Some(script) = script {
        command.arg(script);
    }
    command.args(["fresh-argv", "λ"]);
    command
}

fn unix_millis_now() -> f64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as f64
}

fn assert_bootstrap_process_identity(value: &serde_json::Value, pid: u32, before: f64, after: f64) {
    assert_eq!(value["pid"], pid);
    #[cfg(unix)]
    assert_eq!(value["ppid"], std::process::id());
    assert!((before..=after).contains(&value["now"].as_f64().unwrap()));
    assert!(
        (before..=after).contains(&value["origin"].as_f64().unwrap()),
        "{value}"
    );
}

fn assert_bootstrap_gc_and_paths(value: &mut serde_json::Value, configuration: Configuration) {
    assert_eq!(
        value["gc"],
        if configuration == Configuration::Options {
            "function"
        } else {
            "undefined"
        }
    );
    let executable = Path::new(value["execPath"].as_str().unwrap());
    let prefix = executable
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("lib")
        .join("node");
    assert_eq!(
        value["paths"].as_array_mut().unwrap().pop().unwrap(),
        prefix.to_string_lossy().as_ref()
    );
}

fn assert_bootstrap_matches(
    binary: &std::path::PathBuf,
    cwd: &std::path::PathBuf,
    directory: &std::path::PathBuf,
    expected: [serde_json::Value; 3],
    extension: &str,
) {
    for (configuration, expected) in CONFIGURATIONS.into_iter().zip(expected) {
        assert_eq!(
            run_native_bootstrap(binary, None, configuration, cwd, directory),
            expected,
            "{extension}, {configuration:?}"
        );
    }
}

fn write_bootstrap_entry(entry: &std::path::PathBuf, extension: &str, source: &str) {
    use std::fs;
    fs::write(
        &entry,
        if extension == "cts" {
            format!("const typed: number = 1;\n{source}")
        } else {
            source.into()
        },
    )
    .unwrap();
}

fn compile_bootstrap_entry(
    entry: &std::path::PathBuf,
    sdk: &std::path::PathBuf,
    binary: &std::path::PathBuf,
    report: &std::path::PathBuf,
) {
    use std::process::Command;
    let output = Command::new(env!("CARGO_BIN_EXE_quench"))
        .args(["compile", "--engine-fallback"])
        .arg(&entry)
        .arg("-o")
        .arg(&binary)
        .args(["--profile", "release", "--sdk-report"])
        .arg(&sdk)
        .arg("--report")
        .arg(&report)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
