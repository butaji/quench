//! Rule R-cn: a knob or fact with no reader or no writer is a build error.
//!
//! The items are derived from the source, one line each in `src/staged/knob_fact_table.txt`:
//! - `env NAME`: a `QUENCH_*` environment variable named in the code. A reader is a file whose code
//!   names it on a line that does not set it; a writer is a file that sets it (`.env(`, `set_var(`,
//!   `remove_var(`, `env_remove(`, `rustc-env=` in Rust; `NAME=` in a script, fixture or workflow).
//! - `tier NAME`: a `pub const` or `pub static` of the tier policy (`vm/tier_policy*`). Its writer is
//!   its definition; a reader is a non-test file that names it outside that definition.
//! - `fact NAME`: a sealed fact or proof type of `staged/` (`*Fact`, `*Facts`, `*Proof`). A writer is a
//!   non-test line that constructs it (`Name(`, `Name {`, `Name::`); a reader is any other non-test line
//!   that names it.
//!
//! The derivation is textual: a line counts as a mention when it names the item as a whole word, and
//! a comment is no mention. An environment knob no tree code sets is debt: the table's
//! `env writers debt` count is shrink-only and must reach zero (no allow-list). Every other item needs
//! a reader and a writer. The table must match the source; `QUENCH_KNOB_WRITE=1` rewrites it, and
//! only after a shrink.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The table: relative to the crate's `src`.
const TABLE: &str = "src/staged/knob_fact_table.txt";

/// Directories of the workspace the scan reads: Rust sources and the scripts, fixtures and workflows
/// that set or read knobs.
const ROOTS: &[&str] = &[
    "crates",
    "quench-bench",
    "tests",
    "tools",
    "scripts",
    ".github",
];

/// Directory names skipped by the walk.
const SKIPPED: &[&str] = &["target", "vendor", "node_modules", ".git", "research"];

/// Extensions of the non-Rust files the scan reads (scripts, fixtures, workflows).
const TEXT_EXTENSIONS: &[&str] = &[".sh", ".py", ".js", ".mjs", ".cjs", ".ts", ".yml", ".yaml"];

/// Tokens of a Rust line that set a variable in a child process or in the build.
const WRITE_TOKENS: &[&str] = &[
    ".env(",
    ".envs(",
    "set_var(",
    "remove_var(",
    "env_remove(",
    "rustc-env=",
];

/// The tier policy's module, the one place its constants are defined.
const TIER_POLICY: &str = "crates/quench-runtime/src/vm/tier_policy";

/// The staged layer, where the sealed fact and proof types are defined.
const STAGED: &str = "crates/quench-runtime/src/staged/";

/// One source file: its path relative to the workspace root, its text and whether it is test code.
struct Source {
    path: String,
    text: String,
    rust: bool,
    test: bool,
}

/// One derived item of the table.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Item {
    kind: &'static str,
    name: String,
    readers: BTreeSet<String>,
    writers: BTreeSet<String>,
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

/// Every file under `directory` with one of `extensions`, skipping `SKIPPED` directories.
fn collect(directory: &Path, extensions: &[&str], found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.map(Result::unwrap) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !SKIPPED.contains(&name.as_str()) {
                collect(&path, extensions, found);
            }
        } else if extensions.iter().any(|extension| name.ends_with(extension)) {
            found.push(path);
        }
    }
}

/// Whether a path is test code: a `tests` or `benches` or `examples` directory, or a `*_tests` or
/// `tests` module file.
fn is_test(path: &str) -> bool {
    path.split('/')
        .map(|part| part.strip_suffix(".rs").unwrap_or(part))
        .any(|part| {
            matches!(part, "tests" | "benches" | "examples" | "test_support")
                || part.ends_with("_tests")
        })
}

fn load_sources(root: &Path) -> Vec<Source> {
    let mut paths = Vec::new();
    for directory in ROOTS {
        collect(&root.join(directory), &[".rs"], &mut paths);
        collect(&root.join(directory), TEXT_EXTENSIONS, &mut paths);
    }
    let mut sources: Vec<Source> = paths
        .into_iter()
        .map(|path| {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let rust = relative.ends_with(".rs");
            let test = is_test(&relative);
            Source {
                path: relative,
                text,
                rust,
                test,
            }
        })
        .collect();
    sources.sort_by(|a, b| a.path.cmp(&b.path));
    sources
}

/// The code lines of a source: comments are no mention.
fn code_lines(source: &Source) -> impl Iterator<Item = &str> {
    let comment = if source.rust { "//" } else { "#" };
    source
        .text
        .lines()
        .filter(move |line| !line.trim_start().starts_with(comment))
}

fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The byte offsets where `word` occurs as a whole identifier in `line`.
fn word_positions(line: &str, word: &str) -> Vec<usize> {
    let bytes = line.as_bytes();
    line.match_indices(word)
        .map(|(at, _)| at)
        .filter(|&at| {
            let before = at == 0 || !is_ident(bytes[at - 1]);
            let after = bytes
                .get(at + word.len())
                .is_none_or(|&byte| !is_ident(byte));
            before && after
        })
        .collect()
}

/// Every `QUENCH_*` name in `line`, with the byte offset just past it.
fn knob_names(line: &str) -> Vec<(String, usize)> {
    let bytes = line.as_bytes();
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(offset) = line[from..].find("QUENCH_") {
        let start = from + offset;
        let mut end = start;
        while end < bytes.len()
            && (bytes[end].is_ascii_uppercase()
                || bytes[end].is_ascii_digit()
                || bytes[end] == b'_')
        {
            end += 1;
        }
        let whole = start == 0 || !is_ident(bytes[start - 1]);
        if whole && end > start + "QUENCH_".len() {
            found.push((line[start..end].to_owned(), end));
        }
        from = end.max(start + 1);
    }
    found
}

/// The knob names a Rust code line reads or writes as a whole string literal (`"QUENCH_X"`), as the
/// name of a build-script `rustc-env=` output, or as a `process.env.` read in embedded JavaScript. A name inside a longer string is a label the
/// program prints (`"QUENCH_FACT_STATS {..}"`), not a variable it reads.
fn rust_knob_names(line: &str) -> Vec<(String, usize)> {
    let bytes = line.as_bytes();
    knob_names(line)
        .into_iter()
        .filter(|(name, end)| {
            let start = end - name.len();
            let quoted = start > 0 && bytes[start - 1] == b'"' && bytes.get(*end) == Some(&b'"');
            // A read in embedded JavaScript (`process.env.NAME`) is a reader too.
            quoted || line[..start].ends_with("rustc-env=") || line[..start].ends_with("process.env.")
        })
        .collect()
}

/// Whether a Rust line defines a `const` alias of a knob name.
fn is_knob_alias(line: &str) -> bool {
    line.contains("const ") && line.contains("&str = \"QUENCH_")
}

/// The name a `pub const` or `pub static` line defines, where it is a value (not a `const fn`).
fn value_name(line: &str) -> Option<String> {
    let line = line.trim_start();
    if !line.starts_with("pub") {
        return None;
    }
    let rest = line
        .split_once(" const ")
        .or_else(|| line.split_once(" static "))?
        .1;
    if rest.starts_with("fn ") {
        return None;
    }
    let name: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

/// The name a `pub struct` or `pub enum` line defines.
fn type_name(line: &str) -> Option<String> {
    let line = line.trim_start();
    if !line.starts_with("pub") {
        return None;
    }
    let rest = line
        .split_once(" struct ")
        .or_else(|| line.split_once(" enum "))?
        .1;
    let name: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

/// Whether a line declares something (an `impl`, a `use`, a type) rather than using an item.
fn is_declaration(line: &str) -> bool {
    let mut line = line.trim_start();
    if let Some(rest) = line.strip_prefix("pub(") {
        line = rest
            .split_once(')')
            .map_or("", |(_, after)| after)
            .trim_start();
    } else if let Some(rest) = line.strip_prefix("pub ") {
        line = rest;
    }
    [
        "impl", "use ", "struct ", "enum ", "trait ", "type ", "mod ",
    ]
    .iter()
    .any(|keyword| line.starts_with(keyword))
}

/// Whether a line constructs the type `name`: `name(`, `name::` or `name {` outside a type position.
fn constructs(line: &str, name: &str) -> bool {
    word_positions(line, name).into_iter().any(|at| {
        let after = &line[at + name.len()..];
        let before = line[..at].trim_end().chars().last();
        if after.starts_with('(') || after.starts_with("::") {
            !matches!(before, Some('<' | '&'))
        } else if after.trim_start().starts_with('{') {
            !matches!(before, Some('>' | ':' | '<' | '&'))
        } else {
            false
        }
    })
}

/// The environment knobs: every `QUENCH_*` name a Rust code line names, with its readers and writers.
fn env_items(sources: &[Source]) -> Vec<Item> {
    let mut readers: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut writers: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    // A `const NAME: &str = "QUENCH_*"` names its knob where `NAME` is used: in its own file, and in
    // any other file where the identifier names that one knob (a `pub` const is reached by path).
    let mut per_file: BTreeMap<&str, BTreeMap<String, String>> = BTreeMap::new();
    let mut global: BTreeMap<String, Option<String>> = BTreeMap::new();
    for source in sources.iter().filter(|source| source.rust) {
        for line in code_lines(source).filter(|line| is_knob_alias(line)) {
            let ident = line
                .split_once("const ")
                .and_then(|(_, rest)| rest.split_once(':'))
                .map(|(ident, _)| ident.trim().to_owned());
            if let (Some(ident), Some((knob, _))) = (ident, rust_knob_names(line).into_iter().next()) {
                per_file
                    .entry(source.path.as_str())
                    .or_default()
                    .insert(ident.clone(), knob.clone());
                let entry = global.entry(ident).or_insert_with(|| Some(knob.clone()));
                if entry.as_deref() != Some(knob.as_str()) {
                    *entry = None;
                }
            }
        }
    }
    for source in sources {
        let local = per_file.get(source.path.as_str());
        for line in code_lines(source) {
            if source.rust {
                // The alias definition names its knob without reading or writing it.
                if is_knob_alias(line) {
                    continue;
                }
                let mut names: BTreeSet<String> =
                    rust_knob_names(line).into_iter().map(|(knob, _)| knob).collect();
                for (ident, knob) in &global {
                    let resolved = local.and_then(|own| own.get(ident)).or(knob.as_ref());
                    if let Some(knob) = resolved.filter(|_| !word_positions(line, ident).is_empty())
                    {
                        names.insert(knob.clone());
                    }
                }
                if let Some(own) = local {
                    for (ident, knob) in own {
                        if !word_positions(line, ident).is_empty() {
                            names.insert(knob.clone());
                        }
                    }
                }
                let sets = WRITE_TOKENS.iter().any(|token| line.contains(token));
                for knob in names {
                    let target = if sets { &mut writers } else { &mut readers };
                    target.entry(knob).or_default().insert(source.path.clone());
                }
            } else {
                for (knob, end) in knob_names(line) {
                    let sets = line.as_bytes().get(end) == Some(&b'=')
                        && line.as_bytes().get(end + 1) != Some(&b'=');
                    let target = if sets { &mut writers } else { &mut readers };
                    target.entry(knob).or_default().insert(source.path.clone());
                }
            }
        }
    }
    // The universe is the knobs the Rust code names; a name only a script names is not a knob of it.
    let mut universe: BTreeSet<String> = BTreeSet::new();
    for source in sources.iter().filter(|source| source.rust) {
        for line in code_lines(source) {
            universe.extend(rust_knob_names(line).into_iter().map(|(knob, _)| knob));
        }
    }
    universe
        .into_iter()
        .map(|name| Item {
            kind: "env",
            readers: readers.remove(&name).unwrap_or_default(),
            writers: writers.remove(&name).unwrap_or_default(),
            name,
        })
        .collect()
}

/// The tier policy's constants: each defined in `vm/tier_policy*`, read by the non-test files that
/// name it. Its writer is its definition.
fn tier_items(sources: &[Source]) -> Vec<Item> {
    let mut defined: BTreeMap<String, String> = BTreeMap::new();
    for source in sources
        .iter()
        .filter(|source| source.rust && !source.test && source.path.starts_with(TIER_POLICY))
    {
        for name in code_lines(source).filter_map(value_name) {
            defined.insert(name, source.path.clone());
        }
    }
    defined
        .into_iter()
        .map(|(name, definition)| {
            let mut readers = BTreeSet::new();
            for source in sources.iter().filter(|source| source.rust && !source.test) {
                for line in code_lines(source) {
                    if word_positions(line, &name).is_empty()
                        || (source.path == definition
                            && value_name(line).as_deref() == Some(name.as_str()))
                    {
                        continue;
                    }
                    readers.insert(source.path.clone());
                }
            }
            Item {
                kind: "tier",
                name,
                readers,
                writers: BTreeSet::from([definition]),
            }
        })
        .collect()
}

/// The sealed fact and proof types of `staged/`: constructed by the non-test lines that build them,
/// read by the other non-test lines that name them.
fn fact_items(sources: &[Source]) -> Vec<Item> {
    let mut names: BTreeSet<String> = BTreeSet::new();
    for source in sources
        .iter()
        .filter(|source| source.rust && !source.test && source.path.starts_with(STAGED))
    {
        for name in code_lines(source).filter_map(type_name) {
            if name.ends_with("Fact") || name.ends_with("Facts") || name.ends_with("Proof") {
                names.insert(name);
            }
        }
    }
    names
        .into_iter()
        .map(|name| {
            let (mut readers, mut writers) = (BTreeSet::new(), BTreeSet::new());
            for source in sources.iter().filter(|source| source.rust && !source.test) {
                for line in code_lines(source) {
                    if is_declaration(line) || word_positions(line, &name).is_empty() {
                        continue;
                    }
                    if constructs(line, &name) {
                        writers.insert(source.path.clone());
                    } else {
                        readers.insert(source.path.clone());
                    }
                }
            }
            Item {
                kind: "fact",
                name,
                readers,
                writers,
            }
        })
        .collect()
}

const HEADER: &str = "# Knobs and facts (rule R-cn): one line per QUENCH_* environment knob (`env`), tier-policy\n\
# constant (`tier`) and sealed fact or proof type (`fact`), with the files that read and write it.\n\
# Derived by tests/staged_guards/knob_fact.rs. `writers=-` names no file: an env knob no tree code\n\
# sets is counted in the debt line below. QUENCH_KNOB_WRITE=1 rewrites this file (after a shrink).\n";

/// The header line that records the env writer debt.
const DEBT_PREFIX: &str = "# env writers debt ";

/// The number of `env` items with no in-tree writer.
fn writer_debt(items: &[Item]) -> usize {
    items
        .iter()
        .filter(|item| item.kind == "env" && item.writers.is_empty())
        .count()
}

/// The debt the table records, if it has the line.
fn recorded_debt(table: &str) -> Option<usize> {
    table
        .lines()
        .find_map(|line| line.strip_prefix(DEBT_PREFIX))
        .and_then(|count| count.trim().parse().ok())
}

fn render(items: &[Item]) -> String {
    let mut out = String::from(HEADER);
    out.push_str(&format!("{DEBT_PREFIX}{}\n", writer_debt(items)));
    for item in items {
        let list = |set: &BTreeSet<String>| {
            if set.is_empty() {
                "-".to_owned()
            } else {
                set.iter().cloned().collect::<Vec<_>>().join(",")
            }
        };
        let writers = list(&item.writers);
        out.push_str(&format!(
            "{} {} readers={} writers={}\n",
            item.kind,
            item.name,
            list(&item.readers),
            writers
        ));
    }
    out
}

#[test]
fn every_knob_and_fact_has_a_reader_and_a_writer() {
    let root = workspace_root();
    let sources = load_sources(&root);
    let mut items = env_items(&sources);
    items.extend(tier_items(&sources));
    items.extend(fact_items(&sources));
    items.sort();

    let path = root.join("crates/quench-runtime").join(TABLE);
    let recorded = std::fs::read_to_string(&path).unwrap_or_default();
    let writing = std::env::var_os("QUENCH_KNOB_WRITE").is_some();

    let mut problems = Vec::new();
    for item in &items {
        if item.readers.is_empty() {
            problems.push(format!("{} {}: no reader", item.kind, item.name));
        }
        if item.writers.is_empty() && item.kind != "env" {
            problems.push(format!("{} {}: no writer", item.kind, item.name));
        }
    }

    let debt = writer_debt(&items);
    let unwritten: Vec<&str> = items
        .iter()
        .filter(|item| item.kind == "env" && item.writers.is_empty())
        .map(|item| item.name.as_str())
        .collect();
    let allowed = recorded_debt(&recorded);
    match allowed {
        Some(allowed) if debt > allowed => problems.push(format!(
            "env knobs with no in-tree writer grew: {debt} (allowed {allowed}); this count only shrinks. Unwritten: {}",
            unwritten.join(" ")
        )),
        Some(allowed) if debt < allowed && !writing => problems.push(format!(
            "env writers debt shrank ({allowed} -> {debt}): rerun with QUENCH_KNOB_WRITE=1 to lower {TABLE}"
        )),
        None if !writing => problems.push(format!("{TABLE} has no `{DEBT_PREFIX}` line")),
        _ => {}
    }

    let rendered = render(&items);
    if rendered != recorded {
        let may_write = writing && allowed.is_none_or(|allowed| debt <= allowed);
        if may_write {
            std::fs::write(&path, &rendered).unwrap();
        } else if !writing {
            problems.push(format!(
                "{TABLE} does not match the code ({} items): rerun with QUENCH_KNOB_WRITE=1",
                items.len()
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "knobs and facts without a reader or a writer:\n{}",
        problems.join("\n")
    );
}
