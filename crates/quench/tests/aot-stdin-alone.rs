//! The build-time proof the residual compiler reads for an async function: a run that waits for
//! standard input with nothing else pending proves it the sole source (`stdin_alone`), and a timer
//! pending beside it does not.

use std::{path::Path, process::Command};

/// The journal the build-time evaluation of the residual fixture `name` writes, under a fresh
/// compile cache (a warm one decodes the program instead of compiling it).
fn evaluation(name: &str) -> serde_json::Value {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/residual");
    let work =
        std::env::temp_dir().join(format!("quench-stdin-alone-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let journal = work.join("journal.json");
    for _ in 0..2 {
        let status = Command::new(env!("CARGO_BIN_EXE_quench"))
            .env("XDG_CACHE_HOME", work.join("cache"))
            .args(["compile", "--evaluation-worker"])
            .arg(fixtures.join(name))
            .arg(&journal)
            .stdin(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
    }
    let journal = serde_json::from_slice(&std::fs::read(&journal).unwrap()).unwrap();
    let _ = std::fs::remove_dir_all(&work);
    journal
}

#[test]
fn a_run_that_waits_on_stdin_alone_proves_it_the_sole_source() {
    let journal = evaluation("readline.ts");
    assert_eq!(journal["status"], "waiting", "{journal}");
    assert_eq!(journal["stdin_alone"], true, "{journal}");
}

#[test]
fn a_timer_pending_beside_stdin_is_another_source() {
    let journal = evaluation("readline_timer.ts");
    assert_ne!(journal["stdin_alone"], true, "{journal}");
}
