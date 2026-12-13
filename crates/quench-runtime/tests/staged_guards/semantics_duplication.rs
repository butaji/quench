//! The semantics-duplication test: a JS meaning written by hand in a tier, found by the source
//! signature it leaves rather than by an opcode name (`coverage_tests.rs` counts the names).

use std::path::{Path, PathBuf};

#[path = "semantics_duplication/fingerprints.rs"]
mod fingerprints;
use fingerprints::FINGERPRINTS;

/// One semantic fingerprint: the meaning it identifies, the file that may implement it, and the
/// source signatures of a hand-written re-implementation.
struct Fingerprint {
    name: &'static str,
    /// Files (relative to `crates/`) that implement the meaning; a path ending in `/` covers a directory.
    home: &'static [&'static str],
    /// A line matches when it contains every literal of some group.
    groups: &'static [&'static [&'static str]],
    /// Directories (relative to `crates/`) scanned for this fingerprint alone, beyond `TIER_DIRECTORIES`:
    /// a meaning a host crate re-implements, whose other fingerprints would not apply there.
    also: &'static [&'static str],
}

/// The directories scanned, relative to `crates/`: the interpreter under `vm/`, the engine crate that
/// holds the lane and compiled tiers, and the b-jit (its planner under `src/` and its stencils).
const TIER_DIRECTORIES: &[&str] = &[
    "quench-runtime/src/vm",
    "quench-runtime-engine/src",
    "quench-compiled/src",
    "quench-bjit/src",
    "quench-bjit/stencils",
];

/// The allowances: one `fingerprint path:text` line per hit that is allowed to stand.
const DEBT_FILE: &str = include_str!("../../src/staged/semantics_debt.txt");

/// A hit: a source line outside the home of its fingerprint.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Hit {
    fingerprint: &'static str,
    path: String,
    line: usize,
    text: String,
}

/// One allowance of the debt file, and whether a hit has used it.
struct Allowance {
    fingerprint: String,
    path: String,
    text: String,
    used: bool,
}

/// Whether `relative` (relative to `crates/`) is test code: a `tests` or `*_tests` module file or directory.
fn is_test_file(relative: &str) -> bool {
    relative
        .split('/')
        .map(|part| part.strip_suffix(".rs").unwrap_or(part))
        .any(|part| part == "tests" || part.ends_with("_tests"))
}

/// The directories a scan walks: `TIER_DIRECTORIES` and every fingerprint's `also`, each once.
fn scanned_roots(crates: &Path) -> Vec<PathBuf> {
    let mut directories: Vec<&str> = TIER_DIRECTORIES.to_vec();
    directories.extend(
        FINGERPRINTS
            .iter()
            .flat_map(|fingerprint| fingerprint.also.iter().copied()),
    );
    directories.sort_unstable();
    directories.dedup();
    directories
        .iter()
        .map(|directory| crates.join(directory))
        .collect()
}

/// The `.rs` files of the scanned directories (`scanned_roots`) that are not test code, sorted by path.
/// Each is returned with its path relative to `crates/`, so a home or allowance names it the same way.
fn source_files(crates: &Path) -> Vec<(String, PathBuf)> {
    let mut pending = scanned_roots(crates);
    let mut files = Vec::new();
    while let Some(directory) = pending.pop() {
        let entries = std::fs::read_dir(&directory).unwrap_or_else(|error| {
            panic!("semantics scan directory {}: {error}", directory.display())
        });
        for entry in entries.map(Result::unwrap) {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            if path.extension().and_then(|extension| extension.to_str()) != Some("rs") {
                continue;
            }
            let relative = path
                .strip_prefix(crates)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if !is_test_file(&relative) {
                files.push((relative, path));
            }
        }
    }
    files.sort();
    files
}

/// Whether `text` contains every literal of some group of `fingerprint`.
fn matches(fingerprint: &Fingerprint, text: &str) -> bool {
    fingerprint
        .groups
        .iter()
        .any(|group| group.iter().all(|literal| text.contains(literal)))
}

/// Whether `fingerprint` scans `relative`: a file of `TIER_DIRECTORIES`, or of one of its own `also` directories.
fn in_scope(fingerprint: &Fingerprint, relative: &str) -> bool {
    let under = |directory: &&str| relative.starts_with(&format!("{directory}/"));
    TIER_DIRECTORIES.iter().any(under) || fingerprint.also.iter().any(under)
}

/// Whether `relative` is the home `home`, or lies in it when `home` names a directory.
fn in_home(home: &str, relative: &str) -> bool {
    if home.ends_with('/') {
        relative.starts_with(home)
    } else {
        relative == home
    }
}

/// `source` with each inline test module (`#[cfg(test)]` over `mod name {`) blanked to its line breaks, so
/// the production code after a test module in mid-file is still scanned and every line keeps its number.
pub(crate) fn without_test_modules(source: &str) -> String {
    const TEST: &str = "#[cfg(test)]\nmod ";
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find(TEST) {
        out.push_str(&rest[..at]);
        let module = &rest[at..];
        // A `mod name;` declaration has no body here: keep it and go on.
        let Some(open) = module
            .find(['{', ';'])
            .filter(|&open| module.as_bytes()[open] == b'{')
        else {
            out.push_str(TEST);
            rest = &module[TEST.len()..];
            continue;
        };
        let end = module_end(module, open);
        out.extend(module[..end].chars().filter(|&c| c == '\n'));
        rest = &module[end..];
    }
    out.push_str(rest);
    out
}

/// The offset just past the `}` that closes the block opened at `open` in `module`, or the end of `module`.
fn module_end(module: &str, open: usize) -> usize {
    let mut depth = 0usize;
    module[open..]
        .char_indices()
        .find_map(|(offset, c)| {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(open + offset + 1);
                    }
                }
                _ => {}
            }
            None
        })
        .unwrap_or(module.len())
}

#[test]
fn test_modules_are_left_out_wherever_they_stand() {
    let source = "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn t() { x }\n}\nfn b() {}\n#[cfg(test)]\nmod more;\nfn c() {}\n";
    let code = without_test_modules(source);
    assert_eq!(code.lines().count(), source.lines().count());
    assert!(code.contains("fn b()") && code.contains("fn c()") && !code.contains("fn t()"));
}

/// Appends to `hits` every line of `source` (the file `relative`) that matches a fingerprint outside its
/// home. Inline test modules are left out wherever they stand (`without_test_modules`). A signature split
/// over two lines counts once, at its first line; a comment line is never a hit.
fn scan(relative: &str, source: &str, hits: &mut Vec<Hit>) {
    let code = without_test_modules(source);
    let lines: Vec<&str> = code.lines().map(str::trim).collect();
    for (index, line) in lines.iter().enumerate() {
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let next = lines
            .get(index + 1)
            .copied()
            .filter(|next| !next.starts_with("//"));
        for fingerprint in FINGERPRINTS {
            if !in_scope(fingerprint, relative)
                || fingerprint.home.iter().any(|home| in_home(home, relative))
            {
                continue;
            }
            let spans = next.is_some_and(|next| {
                !matches(fingerprint, next) && matches(fingerprint, &format!("{line} {next}"))
            });
            if matches(fingerprint, line) || spans {
                hits.push(Hit {
                    fingerprint: fingerprint.name,
                    path: relative.to_owned(),
                    line: index + 1,
                    text: (*line).to_owned(),
                });
            }
        }
    }
}

/// The debt file for `hits`: one `fingerprint path:text` line per hit.
fn render_debt(hits: &[Hit]) -> String {
    let mut out = String::from(
        "# Semantic debt: each line allows one hit of a fingerprint (`tests/staged_guards/semantics_duplication.rs`),\n\
        # `fingerprint path:text`, where text is the trimmed source line. A hit outside its home that no line\n\
        # allows fails, and so does a line no hit uses. Lines may only go away. Goal: an empty file.\n",
    );
    for hit in hits {
        out.push_str(&format!("{} {}:{}\n", hit.fingerprint, hit.path, hit.text));
    }
    out
}

/// The allowances of `DEBT_FILE`, one per line that is not a comment.
fn allowances() -> Vec<Allowance> {
    DEBT_FILE
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| {
            let (fingerprint, rest) = line
                .split_once(' ')
                .unwrap_or_else(|| panic!("malformed semantic debt line: {line}"));
            let (path, text) = rest
                .split_once(':')
                .unwrap_or_else(|| panic!("malformed semantic debt line: {line}"));
            Allowance {
                fingerprint: fingerprint.to_owned(),
                path: path.to_owned(),
                text: text.to_owned(),
                used: false,
            }
        })
        .collect()
}

/// Marks the first unused allowance that fits `hit` as used, and reports whether one did: an exact
/// allowance matches the whole trimmed line, any other one a line that contains its text.
fn claim(allowed: &mut [Allowance], hit: &Hit, exact: bool) -> bool {
    let fits = |a: &Allowance| {
        !a.used
            && a.fingerprint == hit.fingerprint
            && a.path == hit.path
            && if exact {
                a.text == hit.text
            } else {
                hit.text.contains(a.text.as_str())
            }
    };
    allowed
        .iter_mut()
        .find(|a| fits(a))
        .map(|a| a.used = true)
        .is_some()
}

/// The hits no allowance covers, as `fingerprint path:line: text` lines, and the allowances no hit
/// uses, as `fingerprint path:text` lines.
fn settle(hits: &[Hit]) -> (Vec<String>, Vec<String>) {
    let mut allowed = allowances();
    // An exact line claims its own allowance first, so a line that contains another allowed line cannot take it.
    let mut pending: Vec<&Hit> = hits
        .iter()
        .filter(|hit| !claim(&mut allowed, hit, true))
        .collect();
    pending.retain(|hit| !claim(&mut allowed, hit, false));
    let unallowed: Vec<String> = pending
        .iter()
        .map(|hit| {
            format!(
                "{} {}:{}: {}",
                hit.fingerprint, hit.path, hit.line, hit.text
            )
        })
        .collect();
    let stale: Vec<String> = allowed
        .iter()
        .filter(|a| !a.used)
        .map(|a| format!("{} {}:{}", a.fingerprint, a.path, a.text))
        .collect();
    (unallowed, stale)
}

/// A JS meaning re-implemented by hand in a tier, by its source signature, is debt; a new one fails.
/// `QUENCH_SEMANTICS_WRITE=1` rewrites `staged/semantics_debt.txt` from the tree after a deliberate change.
#[test]
fn tiers_do_not_reimplement_js_semantics() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let crates = manifest.parent().unwrap();
    let mut hits = Vec::new();
    for (relative, path) in source_files(crates) {
        let source = std::fs::read_to_string(&path).unwrap();
        scan(&relative, &source, &mut hits);
    }
    hits.sort();
    if std::env::var_os("QUENCH_SEMANTICS_WRITE").is_some() {
        std::fs::write(
            manifest.join("src/staged/semantics_debt.txt"),
            render_debt(&hits),
        )
        .unwrap();
        return;
    }
    let (unallowed, stale) = settle(&hits);
    assert!(
        unallowed.is_empty(),
        "hand-written JS semantics outside their home; call the staged home instead:\n{}",
        unallowed.join("\n")
    );
    assert!(
        stale.is_empty(),
        "semantic debt no longer present; remove these lines from staged/semantics_debt.txt (or rerun with QUENCH_SEMANTICS_WRITE=1):\n{}",
        stale.join("\n")
    );
}
