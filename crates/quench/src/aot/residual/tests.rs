//! The residual compiler on its fixtures (`tests/fixtures/residual`): each row one primitive of
//! `for await` over readline's lines, as the program that shows it alone.
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/residual")
        .join(name)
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
    ("lines_kept.ts", Expect::Declines("a growing array of Line")),
    // Nor may a frame read it past the next step, which moves the buffer.
    ("lines_held_across.ts", Expect::Declines("")),
    // A throw out of the loop closes the lines' iterator on the way to the async function's
    // rejection, an abrupt exit the row does not take.
    ("lines_throw.ts", Expect::Declines("IteratorClose")),
];

/// Lua's `setmetatable` of a table at its birth links its class to the `__index` table (`metatables`); a metatable of
/// another hook, or a table read before its metatable is set, declines.
const LUA_METATABLES: &[(&str, Expect)] = &[
    ("lua_class_methods.lua", Expect::Rows),
    (
        "lua_metatable_hooks.lua",
        Expect::Declines("a metatable of the fields"),
    ),
    ("lua_metatable_late.lua", Expect::Declines("may read before")),
];

/// Asserts the residual compiler does with each fixture of `rows` what its row expects.
fn check(rows: &[(&str, Expect)]) {
    for (name, expect) in rows {
        let outcome = super::program_object(&fixture(name), &Default::default(), true);
        match (expect, outcome) {
            (Expect::Rows, Ok(_)) => {}
            (Expect::Declines(text), Err(reason)) => {
                assert!(reason.contains(text), "{name}: declined for {reason}");
            }
            (Expect::Rows, Err(reason)) => panic!("{name}: declined for {reason}"),
            (Expect::Declines(_), Ok(_)) => panic!("{name}: compiled, but must decline"),
        }
    }
}

#[test]
fn residual_readline_primitives() {
    check(PRIMITIVES);
}

#[test]
fn residual_lua_metatables() {
    check(LUA_METATABLES);
}

/// Without the build-time proof an `await` may resume after other work, so the async function is
/// not residual.
#[test]
fn residual_readline_lines_need_stdin_alone() {
    let reason =
        super::program_object(&fixture("readline.ts"), &Default::default(), false).unwrap_err();
    assert!(reason.contains("async"), "{reason}");
}

/// The input row's decoder (`replay_support/utf8.rs`), which the support object links.
use super::utf8;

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

/// The loop summaries (`loop_access::Table`) of the function named `name` in the fixture `file`, by head pc.
fn loops_of(file: &str, name: &str) -> Vec<Option<super::loop_access::Summary>> {
    let mut program = super::specialized(&fixture(file)).expect("the fixture specializes");
    let analysis = super::kinds::analyze(
        &mut program,
        super::kinds::Host::Image { stdin_alone: false },
    )
    .expect("the fixture analyzes");
    let named = |index: usize| {
        let function = program.function(analysis.bodies.origin(index as u32));
        function
            .name
            .and_then(|atom| program.atoms.get(atom as usize))
            .is_some_and(|text| text == name)
    };
    let index = (0..analysis.functions.len())
        .find(|&index| named(index) && analysis.functions[index].is_some())
        .unwrap_or_else(|| panic!("{file}: no function {name}"));
    analysis.functions[index]
        .as_ref()
        .expect("analyzed")
        .loops
        .clone()
}

/// The one summary a function's loops have, if it has exactly one.
fn only_summary(
    loops: Vec<Option<super::loop_access::Summary>>,
) -> Option<super::loop_access::Summary> {
    let mut summaries = loops.into_iter().flatten();
    let found = summaries.next();
    assert!(
        summaries.next().is_none(),
        "more than one loop has a summary"
    );
    found
}

/// navier's lin_solve: the innermost loop's counter `i` (register 14) runs to `width` (register 4), and its accesses are
/// the row bases (`currentRow` 11, `lastRow` 10, `nextRow` 12) and their steps. The outer loops stay without a summary.
#[test]
fn loop_access_row_bases_are_forms_of_the_counter() {
    use super::loop_counter::Bound;
    let summary = only_summary(loops_of("loop_row_bases.js", "lin_solve"))
        .expect("the inner loop has a summary");
    assert_eq!(summary.counter.register, 14);
    assert_eq!(summary.counter.bound, Bound::Register(4));
    assert_eq!(summary.counter.adjust, 0);
    // (pc, array, base, stride, delta, store): x0[currentRow], x[currentRow + 1], x[lastRow + 1], x[nextRow + 1], and the
    // store x[currentRow] (its key copied before the step).
    let expected = [
        (14, 1, 11, 1, 0, false),
        (16, 0, 11, 1, 1, false),
        (19, 0, 10, 1, 1, false),
        (22, 0, 12, 1, 1, false),
        (27, 0, 11, 1, 0, true),
    ];
    assert_eq!(access_tuples(&summary.accesses), expected);
    let guards: Vec<(u16, u16, i64, i64)> = super::loop_access::guards_of(&summary.accesses)
        .iter()
        .map(|g| (g.array, g.base, g.low, g.high))
        .collect();
    assert_eq!(
        guards,
        [(1, 11, 0, 0), (0, 11, 0, 1), (0, 10, 1, 1), (0, 12, 1, 1)]
    );
}

/// The `(pc, array, base, stride, delta, store)` of each access of a loop summary.
fn access_tuples(
    accesses: &[super::loop_access::Access],
) -> Vec<(usize, u16, u16, i64, i64, bool)> {
    accesses
        .iter()
        .map(
            |&super::loop_access::Access {
                 pc,
                 array,
                 base,
                 stride,
                 delta,
                 store,
             }| (pc, array, base, stride, delta, store),
        )
        .collect()
}

/// A loop that pushes (a call may grow any array) has no summary. An append `a[a.length] = i` is no fixture: the
/// residual analysis declines a growing store with a length key before any summary.
#[test]
fn loop_access_growing_loops_have_none() {
    assert!(only_summary(loops_of("loop_grows.js", "push")).is_none());
}

/// A loop that stores the captured variable its test reads has no summary.
#[test]
fn loop_access_captured_store_has_none() {
    assert!(only_summary(loops_of("loop_captured_store.js", "resize")).is_none());
}

/// A store at the counter has a summary, and a loop that calls has none.
#[test]
fn loop_access_store_at_counter_and_calls() {
    let fill = only_summary(loops_of("loop_guarded.js", "fill"))
        .expect("the store at the counter has a summary");
    assert_eq!(fill.accesses.len(), 1);
    assert!(fill.accesses[0].store);
    assert!(only_summary(loops_of("loop_guarded.js", "calls")).is_none());
}
