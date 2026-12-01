//! AOT bootstrap tests: framework images.

use super::*;

#[test]
fn framework_graphs_admit_original_js_and_ts_without_running_applications() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/npm-perf/workloads");
    for fixture in [
        "react-ssr.cjs",
        "react-ssr.cts",
        "next-route-generate.cjs",
        "next-route-generate.cts",
    ] {
        let mut manifest = SourceManifest::default();
        let graph = manifest.add_module_graph(&root.join(fixture)).unwrap();
        eprintln!(
            "{fixture}: {} files, {} source units, {} builtins, {} requirements",
            graph.files.len(),
            manifest.units().len(),
            graph.builtins.len(),
            graph.requirements.len()
        );
        for requirement in &graph.requirements {
            eprintln!("  {requirement:?}");
        }
        let count = manifest.units().len();
        let compiled = manifest.compile().unwrap();
        assert_eq!(compiled.units.len(), count);
        assert!(compiled.units.len() > 1);
    }
}

#[test]
#[ignore = "explicit compile-command framework qualification"]
fn compile_command_builds_source_independent_framework_js_and_ts() {
    qualify_compile_command_frameworks("iteration", Some(pinned_support_report()));
}

#[test]
#[ignore = "explicit default release framework compile/link qualification"]
fn release_compile_command_builds_source_independent_framework_js_and_ts() {
    qualify_compile_command_frameworks("release", None);
}

#[test]
#[ignore = "explicit framework native executable link checks"]
fn framework_images_execute_original_js_and_ts_and_match_node() {
    use std::{fs, process::Command};
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/npm-perf/workloads");
    let node = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
        .args(["-p", "process.execPath"])
        .output()
        .unwrap();
    assert!(node.status.success());
    let node = String::from_utf8(node.stdout).unwrap().trim().to_owned();
    let directory =
        std::env::temp_dir().join(format!("quench-native-frameworks-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    for fixture in [
        "react-ssr.cjs",
        "react-ssr.cts",
        "next-route-generate.cjs",
        "next-route-generate.cts",
    ] {
        check_framework_fixture(&fixtures, &directory, &node, fixture);
    }
}

fn check_framework_fixture(
    fixtures: &std::path::Path,
    directory: &std::path::PathBuf,
    node: &str,
    fixture: &str,
) {
    use std::{fs, process::Command};
    let original_entry = fixtures.join(fixture).canonicalize().unwrap();
    let mut original = SourceManifest::default();
    let original_graph = original.add_module_graph(&original_entry).unwrap();
    let source_directory = directory.join(format!("{fixture}-sources"));
    let app_root = source_directory.join("app");
    let original_app_root = fixtures.parent().unwrap().canonicalize().unwrap();
    copy_graph_sources(&original_graph, &original_app_root, &app_root);
    let entry = app_root
        .join(original_entry.strip_prefix(&original_app_root).unwrap())
        .canonicalize()
        .unwrap();
    let mut manifest = SourceManifest::default();
    let graph = manifest.add_module_graph(&entry).unwrap();
    manifest
        .extend(SourceManifest::capture_for_graph(&graph).unwrap())
        .unwrap();
    eprintln!(
        "native {fixture}: {} files, {} source units, {} requirements",
        graph.files.len(),
        manifest.units().len(),
        graph.requirements.len()
    );
    let executable = link_framework_executable(manifest, directory, fixture);
    let oracle = run_framework_image(Command::new(&node).arg(&entry), directory, fixture);
    fs::remove_dir_all(&source_directory).unwrap();
    assert!(!entry.exists());
    let native = run_framework_image(&mut Command::new(&executable), directory, fixture);
    assert_eq!(native, oracle, "{fixture}");
    report_framework_parity(fixture, &executable);
}

fn link_framework_executable(
    manifest: SourceManifest,
    directory: &std::path::PathBuf,
    fixture: &str,
) -> std::path::PathBuf {
    let inputs = manifest
        .compile()
        .unwrap()
        .emit(
            &directory.join(format!("{fixture}-images")),
            &quench_runtime::NativeTarget::default(),
            quench::aot::ImageHost::Node,
        )
        .unwrap();
    let executable = directory.join(fixture);
    link_images(&inputs, &executable);
    executable
}

fn report_framework_parity(fixture: &str, executable: &std::path::PathBuf) {
    eprintln!(
        "native {fixture}: Node parity passed; executable={}",
        executable.display()
    );
}

fn run_framework_image(
    command: &mut std::process::Command,
    directory: &std::path::Path,
    fixture: &str,
) -> serde_json::Value {
    let output = command
        .env_clear()
        .env("NODE_ENV", "release")
        .env("QUENCH_BENCH_ROUNDS", "20")
        .env("QUENCH_BENCH_WARMUPS", "5")
        .current_dir(&directory)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{fixture}: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    json.as_object_mut().unwrap().remove("elapsedMs");
    json.as_object_mut().unwrap().remove("operationsPerSecond");
    json
}
