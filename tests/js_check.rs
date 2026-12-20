//! Parse-only checks must report early errors and leave the script unevaluated.

use std::process::Command;

#[test]
fn check_rejects_early_errors_without_running_the_program() {
    let path = std::env::temp_dir().join(format!("qx-check-{}.js", std::process::id()));
    let check = |src| {
        std::fs::write(&path, src).unwrap();
        Command::new(env!("CARGO_BIN_EXE_qx")).args(["js", "--check"]).arg(&path).output().unwrap()
    };
    let valid = check("throw new Error('script ran');");
    let invalid = check("let name; let name;");
    std::fs::remove_file(path).unwrap();
    assert!(valid.status.success(), "{}", String::from_utf8_lossy(&valid.stderr));
    assert!(valid.stdout.is_empty());
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("already been declared"));
}
