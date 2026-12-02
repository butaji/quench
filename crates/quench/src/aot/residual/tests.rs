//! The residual compiler on its fixtures (`tests/fixtures/residual`).
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/residual").join(name)
}

/// `for await` over readline's lines of standard input compiles to a residual whose every instruction is a row or a
/// fold, where the build-time run proved standard input the sole pending source.
#[test]
fn residual_readline_lines_compile_by_rows() {
    let (_, provenance) = super::program_object(&fixture("readline.ts"), true).unwrap();
    assert!(provenance.hand.is_empty(), "hand-lowered: {:?}", provenance.hand);
    assert!(provenance.row > 0);
}

/// Without that proof an `await` may resume after other work, so the async function is not residual.
#[test]
fn residual_readline_lines_need_stdin_alone() {
    let reason = super::program_object(&fixture("readline.ts"), false).unwrap_err();
    assert!(reason.contains("async"), "{reason}");
}
