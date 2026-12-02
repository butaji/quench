//! Node oracle, native runner, and compile helpers shared by the AOT bootstrap tests.

pub(super) fn run_node_oracle(entry: &std::path::PathBuf) -> std::process::Output {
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

pub(super) fn run_native_binary(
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

pub(super) fn compile_report_first_entry(
    entry: &std::path::PathBuf,
    sdk: &std::path::PathBuf,
    binary: &std::path::PathBuf,
    report: &std::path::PathBuf,
) {
    use std::process::Command;
    let compile = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg("compile")
        .arg("--engine-fallback")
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

pub(super) fn compile_report_last_entry(
    entry: &std::path::PathBuf,
    sdk: &impl AsRef<std::ffi::OsStr>,
    binary: &std::path::PathBuf,
    report: &std::path::PathBuf,
) {
    use std::process::Command;
    let compile = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg("compile")
        .arg("--engine-fallback")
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

pub(super) fn assert_jit_modes_match(entry: &std::path::PathBuf, oracle: &std::process::Output) {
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
        assert_eq!(actual.stdout, oracle.stdout);
        assert_eq!(actual.stderr, oracle.stderr);
    }
}
