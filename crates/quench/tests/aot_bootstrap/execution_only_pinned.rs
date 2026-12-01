//! AOT bootstrap tests: execution only pinned.

use super::*;

#[test]
#[ignore = "explicit execution-only SDK admission check"]
fn execution_only_support_rejects_source_and_unlinked_code_in_every_mode() {
    use std::{fs, process::Command};
    let directory =
        std::env::temp_dir().join(format!("quench-sdk-admission-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let program = directory.join("unlinked.qbc");
    quench_runtime::Engine::specialize("print('UNLINKED_EXECUTED');", "unlinked.js")
        .unwrap()
        .write_binary(&program)
        .unwrap();
    let support = quench::aot::NativeSupport::from_cargo_report(&pinned_support_report())
        .unwrap()
        .report();
    let runtime = Path::new(support["runtime_library"].as_str().unwrap());
    let executable = directory.join("sdk-admission");
    compile_sdk_admission(&support, runtime, &executable);
    let output = Command::new(executable)
        .arg(program)
        .env_clear()
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        b"execution-only support rejects source and unlinked code in every mode\n"
    );
    assert!(output.stderr.is_empty());
    fs::remove_dir_all(directory).unwrap();
}

fn add_sdk_codegen_flags(compiler: &mut std::process::Command, support: &serde_json::Value) {
    if support["rust_lto"] == true {
        compiler.arg("-C").arg("lto=thin");
    }
    for path in support["native_search_paths"].as_array().unwrap() {
        compiler.arg("-L").arg(path.as_str().unwrap());
    }
}

fn compile_sdk_admission(
    support: &serde_json::Value,
    runtime: &std::path::Path,
    executable: &std::path::PathBuf,
) {
    use std::process::Command;
    let mut compiler = Command::new("rustc");
    compiler
        .args(["--edition=2024", "-C", "panic=abort", "-C", "debuginfo=0"])
        .arg("-C")
        .arg(format!(
            "opt-level={}",
            support["optimization_level"].as_str().unwrap()
        ))
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/aot-bootstrap/execution-only.rs"))
        .arg("--extern")
        .arg(format!("quench_runtime={}", runtime.display()))
        .arg("--extern")
        .arg(format!(
            "quench={}",
            support["node_library"].as_str().unwrap()
        ))
        .arg("-L")
        .arg(format!(
            "dependency={}",
            runtime.parent().unwrap().display()
        ))
        .arg("-o")
        .arg(&executable);
    add_sdk_codegen_flags(&mut compiler, support);
    let output = compiler.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
