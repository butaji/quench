//! Command-line JavaScript parsing and execution.

use std::process::{Command, Output};

fn run(name: &str, flags: &[&str], src: &str) -> Output {
    let path = std::env::temp_dir().join(format!("qx-{name}-{}.js", std::process::id()));
    std::fs::write(&path, src).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_qx")).arg("js").args(flags).arg(&path).output();
    std::fs::remove_file(path).unwrap();
    result.unwrap()
}

#[test]
fn check_rejects_early_errors_without_running_the_program() {
    let check = |src| run("check", &["--check"], src);
    let valid = check("throw new Error('script ran');");
    let invalid = check("let name; let name;");
    assert!(valid.status.success(), "{}", String::from_utf8_lossy(&valid.stderr));
    assert!(valid.stdout.is_empty());
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("already been declared"));
}

#[test]
fn catch_receives_the_thrown_value_before_finally_runs() {
    let result = run("catch", &[], "var n = 0; try { throw 2; } catch (e) { n = e; } finally { n += 3; } print(n);");
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(result.stdout, b"5\n");
}

#[test]
fn a_deep_binary_chain_parses_and_runs_without_overflowing_either_stack() {
    // A left spine used to exhaust the parser stack and then the generated compiler's VM stack.
    let terms = vec!["1"; 60_000].join(" + ");
    let script = format!("var x = {terms}; print(x);");
    let check = run("chain", &["--check"], &script);
    assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stderr));
    assert!(check.stdout.is_empty());
    let result = run("chain", &[], &script);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(result.stdout, b"60000\n");
}
