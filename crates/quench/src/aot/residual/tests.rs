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

/// The input row's decoder (`replay_support/utf8.rs`), which the support object links.
#[path = "../replay_support/utf8.rs"]
mod utf8;

/// The decoder's units for `bytes` read in two chunks split at `cut`.
fn decoded(bytes: &[u8], cut: usize) -> Vec<u16> {
    let mut decoder = utf8::Utf8::START;
    let mut units = vec![0; bytes.len() + 2];
    let (first, second) = bytes.split_at(cut);
    // SAFETY: each chunk's units fit `units` past those before it (`Utf8::decode`'s room).
    let mut length = unsafe { decoder.decode(first, units.as_mut_ptr()) };
    length += unsafe { decoder.decode(second, units.as_mut_ptr().add(length)) };
    units.truncate(length);
    units.extend(decoder.end());
    units
}

/// Read in any two chunks, the input decodes as one UTF-8 text does: one U+FFFD per maximal
/// invalid subpart (Rust's lossy decoding follows the same rule as StringDecoder).
#[test]
fn residual_input_decodes_utf8_across_chunks() {
    let inputs: &[&[u8]] = &[
        b"plain ascii\n",
        "caf\u{e9} \u{20ac} \u{1f600}\r\n".as_bytes(),
        b"\xC0\xAF \xE0\x80\xAF \xED\xA0\x80 \xF4\x90\x80\x80",
        b"\xE2\x82 cut \xF0\x9F\x98",
        b"\xFF\xFE\x80\xBF\xC2",
        "a whole word of ascii, then \u{e9}, then words again\n\u{1f600}".as_bytes(),
    ];
    for bytes in inputs {
        let expected: Vec<u16> = String::from_utf8_lossy(bytes).encode_utf16().collect();
        for cut in 0..=bytes.len() {
            assert_eq!(decoded(bytes, cut), expected, "{bytes:?} cut at {cut}");
        }
    }
}
