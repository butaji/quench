//! AOT bootstrap tests: bootstrap images.

use super::*;

#[test]
fn bootstrap_worker_residualizes_initialization_without_running_the_application() {
    use std::fs;
    let directory = std::env::temp_dir().join(format!(
        "quench-native-bootstrap-worker-{}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    let program = quench_runtime::Engine::specialize(
        "throw new Error('application training is forbidden');",
        "bootstrap-entry.js",
    )
    .unwrap();
    let metadata = directory.join("entry.bin");
    program.write_binary(&metadata).unwrap();
    let bootstrap = directory.join("bootstrap.bin");
    let prepared = run_bootstrap_worker(&metadata, &bootstrap, false);
    assert!(
        prepared.status.success(),
        "{}",
        String::from_utf8_lossy(&prepared.stderr)
    );
    assert!(!fs::read(&bootstrap).unwrap().is_empty());
    let incompatible = directory.join("incompatible.bin");
    let rejected = run_bootstrap_worker(&metadata, &incompatible, true);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("process-specific configuration"));
    assert!(!incompatible.exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn rust_sdk_contributes_no_guest_source_and_capture_does_not_run_the_entry() {
    use std::fs;
    let directory =
        std::env::temp_dir().join(format!("quench-warning-stage-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let entry = directory.join("entry.cjs");
    fs::write(&entry, "require('node:fs/promises'); require('node:util'); require('node:domain'); throw new Error('application entry must not run');").unwrap();
    let graph = SourceManifest::default().add_module_graph(&entry).unwrap();
    let staged = SourceManifest::capture_for_graph(&graph).unwrap();
    assert_eq!(staged.units().len(), 0);
    assert!(staged.assets().files.is_empty());
    assert!(staged.assets().views.is_empty());
    assert!(staged.assets().modules.is_empty());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn rust_bootstrap_entry_compiles_without_sdk_guest_units() {
    let manifest = SourceManifest::capture_bootstrap().unwrap();
    assert_eq!(
        manifest.units().len(),
        0,
        "Rust bootstrap must not generate guest code"
    );
    let count = manifest.units().len();
    let compiled = manifest.compile().unwrap();
    assert_eq!(compiled.units.len(), count);
    let mut object_bytes = 0;
    let mut functions = 0;
    for (index, unit) in compiled.units.iter().enumerate() {
        functions += unit.program.function_count();
        let module = lower_native_js_module(&unit.program, &format!("bootstrap_{index}")).unwrap();
        object_bytes += emit_native_module("bootstrap", module.functions, module.data)
            .unwrap()
            .len();
    }
    let module = lower_native_js_module(&compiled.entry, "entry").unwrap();
    object_bytes += emit_native_module("entry", module.functions, module.data)
        .unwrap()
        .len();
    eprintln!(
        "bootstrap: {count} source units, {functions} functions, {object_bytes} object bytes"
    );
    assert!(object_bytes > 0);
}

/// Set both rlib paths from Cargo's exact execution-only build artifacts.
#[test]
#[ignore = "explicit native executable link check"]
fn bootstrap_images_link_and_execute_in_node_host() {
    use std::{fs, process::Command};
    let manifest = SourceManifest::capture_bootstrap().unwrap();
    let count = manifest.units().len();
    let directory = std::env::temp_dir().join(format!(
        "quench-native-node-bootstrap-{}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    let inputs = manifest
        .compile()
        .unwrap()
        .emit(
            &directory.join("images"),
            &quench_runtime::NativeTarget::default(),
            quench::aot::ImageHost::Node,
        )
        .unwrap();
    let executable = directory.join("native-node-bootstrap");
    link_images(&inputs, &executable);
    let output = Command::new(&executable)
        .env_clear()
        .current_dir(&directory)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("native Node bootstrap passed: {count} sources\n")
    );
    fs::remove_dir_all(directory).unwrap();
}

#[test]
#[ignore = "explicit execution-only SDK metadata admission check"]
fn bootstrap_images_reject_missing_frozen_sdk_preparation() {
    use std::fs;
    let directory = std::env::temp_dir().join(format!(
        "quench-sdk-missing-preparation-{}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    let entry = directory.join("entry.cjs");
    fs::write(&entry, "require('node:util');").unwrap();
    let mut manifest = SourceManifest::default();
    let graph = manifest.add_module_graph(&entry).unwrap();
    manifest
        .extend(SourceManifest::capture_for_graph(&graph).unwrap())
        .unwrap();
    let mut compiled = manifest.compile().unwrap();
    let (path, file) = compiled
        .assets
        .files
        .iter_mut()
        .find(|(path, _)| path.ends_with("lib/internal/per_context/primordials.js"))
        .expect("bootstrap captures primordials");
    assert!(file.prepared.take().is_some());
    let missing = path.display().to_string();
    let inputs = compiled
        .emit(
            &directory.join("images"),
            &quench_runtime::NativeTarget::default(),
            quench::aot::ImageHost::Node,
        )
        .unwrap();
    let executable = directory.join("missing-preparation");
    link_images(&inputs, &executable);
    assert_missing_preparation_rejected(executable, &directory, &missing);
    fs::remove_dir_all(directory).unwrap();
}

fn run_bootstrap_worker(metadata: &Path, output: &Path, configured: bool) -> std::process::Output {
    use std::process::Command;
    let mut command = Command::new(env!("CARGO_BIN_EXE_quench"));
    command
        .env_clear()
        .args(["compile", "--bootstrap-worker"])
        .arg(&metadata)
        .arg(output);
    if configured {
        command.env("HOME", "/different-bootstrap-configuration");
    }
    command.output().unwrap()
}

fn assert_missing_preparation_rejected(
    executable: std::path::PathBuf,
    directory: &std::path::PathBuf,
    missing: &str,
) {
    use std::process::Command;
    let output = Command::new(executable)
        .env_clear()
        .current_dir(&directory)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains(&format!(
            "SDK module has no frozen source preparation: {missing}"
        )),
        "{stderr}"
    );
}
