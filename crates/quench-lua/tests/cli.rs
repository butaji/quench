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

#[cfg(feature = "jit")]
fn tail_callee_trace(definitions: &str) -> String {
    let source = format!(
        "{definitions}
         local sum = 0
         for i = 1, 1000 do
             local a, b = forward(i)
             sum = sum + a + b
         end
         print(sum)"
    );
    let output = Command::new(CLI)
        .env("QUENCH_TRACE", "js-jit")
        .args(["-e", &source])
        .output()
        .unwrap();
    let trace = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{trace}");
    assert_eq!(output.stdout, b"1002000\n");
    // The first definition is the tail callee. No ordinary call seeds its link.
    trace
        .lines()
        .find(|line| {
            (line.starts_with("QUENCH_LANE_STATE ") || line.starts_with("QUENCH_LANE_BODY "))
                && line.contains(r#""function":1,"#)
        })
        .unwrap_or_else(|| panic!("tail callee never warmed up\n{trace}"))
        .to_owned()
}

#[cfg(feature = "jit")]
#[test]
fn a_callee_reached_only_by_tail_calls_warms_up_and_returns_both_values() {
    tail_callee_trace(
        "local function pair(x) return x, x + 1 end
         local function forward(x) return pair(x) end",
    );
}

#[cfg(feature = "jit")]
#[test]
fn an_open_argument_window_links_its_own_tail_callee() {
    let state = tail_callee_trace(
        "local function pair(a, b, c) return c, b end
         local function identity(x) return x end
         local function forward(x) return pair(0, x, identity(x + 1)) end",
    );
    // A view alone can exist even if every window misses. A short callee
    // releases its claim after the first entry when the scheduler holds it.
    let held_after_entry = state.contains(
        r#""state":"held","entries":1,"claimed":false,"warming":false"#,
    );
    assert!(
        state.starts_with("QUENCH_LANE_BODY ")
            || state.contains(r#""claimed":true"#)
            || held_after_entry,
        "tail callee never entered through its argument window: {state}"
    );
}
