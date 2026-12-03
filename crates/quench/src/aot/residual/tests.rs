//! The residual compiler on its fixtures (`tests/fixtures/residual`): each row one primitive of
//! `for await` over readline's lines, as the program that shows it alone.
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/residual").join(name)
}

/// What the residual compiler does with a fixture, given the build-time proof that standard
/// input is its sole pending source: compiles every instruction by a row or a fold, or declines
/// with a reason holding this text.
enum Expect {
    Rows,
    Declines(&'static str),
}

/// Each primitive: its fixture, and what the compiler does with it.
const PRIMITIVES: &[(&str, Expect)] = &[
    // An import, a lines iteration, a line's length: the smallest whole program.
    ("lines_count.ts", Expect::Rows),
    // A line's units scanned under the bound a comparison proves (`charCodeAt`).
    ("readline.ts", Expect::Rows),
    // An interface reads standard input only where its options name it.
    ("lines_no_input.ts", Expect::Declines("standard input")),
    // A finite `crlfDelay` pairs a `\r\n` split across reads by time, which the row does not.
    ("lines_crlf_finite.ts", Expect::Declines("crlfDelay")),
    // A line borrows the input's buffer: the heap may not hold it.
    ("lines_kept.ts", Expect::Declines("push")),
    // Nor may a frame read it past the next step, which moves the buffer.
    ("lines_held_across.ts", Expect::Declines("")),
    // A throw out of the loop closes the lines' iterator on the way to the async function's
    // rejection, an abrupt exit the row does not take.
    ("lines_throw.ts", Expect::Declines("IteratorClose")),
];

#[test]
fn residual_readline_primitives() {
    for (name, expect) in PRIMITIVES {
        let outcome = super::program_object(&fixture(name), true);
        match (expect, outcome) {
            (Expect::Rows, Ok((_, provenance))) => {
                assert!(provenance.hand.is_empty(), "{name}: hand-lowered {:?}", provenance.hand);
            }
            (Expect::Declines(text), Err(reason)) => {
                assert!(reason.contains(text), "{name}: declined for {reason}");
            }
            (Expect::Rows, Err(reason)) => panic!("{name}: declined for {reason}"),
            (Expect::Declines(_), Ok(_)) => panic!("{name}: compiled, but must decline"),
        }
    }
}

/// Without the build-time proof an `await` may resume after other work, so the async function is
/// not residual.
#[test]
fn residual_readline_lines_need_stdin_alone() {
    let reason = super::program_object(&fixture("readline.ts"), false).unwrap_err();
    assert!(reason.contains("async"), "{reason}");
}
