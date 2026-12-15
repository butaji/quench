//! Process-boundary behavior shared by the direct and Rust entry points.

use std::io::Write;
use std::process::{Command, Stdio};

const CLI: &str = env!("CARGO_BIN_EXE_quench-lua");

#[test]
fn stdin_preserves_arguments_and_flushes_without_a_newline() {
    let mut child = Command::new(CLI)
        .args(["--no-jit", "-", "first arg", "last"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"io.write(arg[1], " ", arg[2])"#)
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    assert_eq!(result.stdout, b"first arg last");
}

#[test]
fn failure_preserves_prior_output_and_exit_status() {
    let result = Command::new(CLI)
        .args([
            "--no-jit",
            "-e",
            "io.write('before')",
            "-e",
            "error('stop')",
        ])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert_eq!(result.stdout, b"before");
    assert!(result.stderr.starts_with(b"quench-lua: "));
}

#[test]
fn mode_listing_matches_runtime_order_and_flags() {
    let output = Command::new(CLI).arg("--print-modes").output().unwrap();
    assert!(output.status.success());
    let listing = String::from_utf8(output.stdout).unwrap();
    let mut rows = listing.lines();
    for (_, name, flag) in quench_runtime::jit_mode::MODES {
        let mut columns = rows.next().unwrap().split_whitespace();
        assert_eq!(columns.next(), Some(name));
        assert_eq!(columns.next(), flag);
        assert_eq!(columns.next(), None);
    }
    assert_eq!(rows.next(), None);
}
