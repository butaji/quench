//! Fails when the repository says the same thing twice (`duplicates`) or decides the same case
//! analysis twice (`decision_trees`), when a function or file outgrows the manifesto's size
//! laws (`shape`), when a hot path hashes, scans or allocates (`hot_path`), when the engine
//! tests a guest program's own names (`guest_names`) or recognizes a function by its bytecode
//! shape (`fingerprints`), when an engine concept gains a second definition or an analysis a
//! second run (`concepts`), when a body spells an unnamed number
//! (`magic`), when data is laid out against data-oriented design (`data_layout`), or when
//! code tests a function's address for identity (`fn_identity`), when a fast path carries its
//! slow path inline (`fast_paths`), or when statements are packed
//! onto long lines (`line_packing`, reported by `--packing`, never gating), or when the edge's sealing
//! trait is implemented outside quench-edge (`edge_seal`). Every measure runs
//! on the source as rustfmt lays it out (`normalize`), so reformatting cannot move one.
//!
//! usage: quench-lint [--update | --lower] [--packing] [ROOT...]
//! (default roots: crates quench-bench/src tools; `--lower` reads the whole tree only)

mod catalog;
mod concepts;
mod data_layout;
mod decision_trees;
mod duplicates;
mod edge_seal;
mod fast_paths;
mod fingerprints;
mod fn_identity;
mod guest_names;
mod hot_path;
mod line_packing;
mod magic;
mod native_forms;
mod normalize;
mod shape;
mod test_paths;
mod token_text;

pub(crate) use test_paths::in_test_path;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    thread,
};

const DEFAULT_ROOTS: &[&str] = &["crates", "quench-bench/src", "tools"];
/// Checked-out third-party corpora and build output, not Quench code.
const SKIPPED_DIRECTORIES: &[&str] = &[
    "target",
    "testsuite",
    "node_modules",
    "jetstream",
    "js-engine-benchmark",
];

/// Whether an operator tests equality (`==` or `!=`).
pub(crate) fn is_equality(op: &syn::BinOp) -> bool {
    matches!(op, syn::BinOp::Eq(_) | syn::BinOp::Ne(_))
}

const OVERSIZED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/oversized.txt");
const UPDATE_FLAG: &str = "--update";
const LOWER_FLAG: &str = "--lower";
const PACKING_FLAG: &str = "--packing";
const FLAG_PREFIX: &str = "--";

/// What a run was asked: how it may rewrite the recorded list, and the roots it reads.
struct Request {
    update: bool,
    lower: bool,
    packing: bool,
    roots: Vec<String>,
}

impl Request {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let (flags, roots): (Vec<String>, Vec<String>) = args
            .into_iter()
            .partition(|arg| arg.starts_with(FLAG_PREFIX));
        let asked = |flag: &str| flags.iter().any(|candidate| candidate == flag);
        let (update, lower, packing) = (asked(UPDATE_FLAG), asked(LOWER_FLAG), asked(PACKING_FLAG));
        if lower && !roots.is_empty() {
            return Err(format!("{LOWER_FLAG} reads the whole tree: give no ROOT"));
        }
        let roots = if roots.is_empty() {
            DEFAULT_ROOTS.iter().map(|root| root.to_string()).collect()
        } else {
            roots
        };
        Ok(Self {
            update,
            lower,
            packing,
            roots,
        })
    }
}

fn rust_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        let skipped = path
            .file_name()
            .is_some_and(|name| SKIPPED_DIRECTORIES.iter().any(|skip| name == *skip));
        if path.is_dir() && !skipped {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

/// Group sites by their original key in sorted file order, even when a
/// duplicate spans workers.
fn merge_sites<K: Ord, V>(all: &mut BTreeMap<K, Vec<V>>, part: BTreeMap<K, Vec<V>>) {
    for (key, sites) in part {
        all.entry(key).or_default().extend(sites);
    }
}

#[derive(Default)]
struct Scan {
    repeated: duplicates::Duplicates,
    oversized: shape::Measures,
    trees: decision_trees::DecisionTrees,
    packed: shape::Measures,
    concepts: concepts::Found,
    sealed: Vec<String>,
}

impl Scan {
    fn part(
        files: &[PathBuf],
        layout: &normalize::Layout,
        traits: &[String],
        packing: bool,
    ) -> Result<Self, String> {
        let mut found = Self::default();
        for path in files {
            // All previous syntax and spans have been dropped. Only owned facts escape.
            proc_macro2::extra::invalidate_current_thread_spans();
            let source = layout.read(path)?;
            let file = path.display().to_string();
            found.repeated.scan(&file, &source.syntax);
            if packing {
                line_packing::scan(&file, &source.text, &source.syntax, &mut found.packed);
            }
            shape::scan(
                &file,
                &source.text,
                &source.syntax,
                &mut found.oversized,
                &mut found.trees,
            );
            found.concepts.scan(&file, &source, traits);
            edge_seal::scan(&file, &source.syntax, &mut found.sealed);
        }
        Ok(found)
    }

    fn merge(&mut self, mut part: Self) {
        self.repeated.merge(part.repeated);
        self.trees.merge(part.trees);
        self.concepts.merge(part.concepts);
        self.packed.extend(part.packed);
        self.sealed.extend(part.sealed);
        // Per-file measures use last write. The inline count spans all files.
        if let Some(count) = part.oversized.remove(fast_paths::TOTAL) {
            *self
                .oversized
                .entry(fast_paths::TOTAL.to_owned())
                .or_default() += count;
        }
        self.oversized.extend(part.oversized);
    }
}

fn scan(files: &[PathBuf], packing: bool) -> Result<Scan, String> {
    let layout = &normalize::Layout::new()?;
    let traits = &concepts::staged_traits(files);
    let workers = thread::available_parallelism().map_or(1, usize::from);
    let chunk = files.len().div_ceil(workers).max(1);
    thread::scope(|scope| {
        let jobs: Vec<_> = files
            .chunks(chunk)
            .map(|part| scope.spawn(move || Scan::part(part, layout, traits, packing)))
            .collect();
        let mut found = Scan::default();
        for job in jobs {
            found.merge(job.join().map_err(|_| "scan worker panicked")??);
        }
        Ok(found)
    })
}

/// `listing` with the entries that shrank or no longer offend lowered, written back to the list;
/// the listing as it was if it needs no lowering or cannot be written.
fn lower(listing: String, current: &shape::Measures) -> String {
    let (lowered, changes) = shape::lower(&listing, current);
    if changes.is_empty() {
        return listing;
    }
    changes.iter().for_each(|change| println!("{change}"));
    match fs::write(OVERSIZED, &lowered) {
        Ok(()) => lowered,
        Err(error) => {
            eprintln!("quench-lint: cannot write {OVERSIZED}: {error}");
            listing
        }
    }
}

/// Compares the measures with the recorded list, rewritten first as the request allows;
/// returns the departures.
fn settle(oversized: &shape::Measures, request: &Request) -> usize {
    let mut listing = fs::read_to_string(OVERSIZED).unwrap_or_default();
    if request.lower {
        listing = lower(listing, oversized);
    }
    // A guest-name test has no allowance: `oversized.txt` cannot grandfather one.
    let recorded_map = match shape::parse(&listing) {
        Ok(map) => map,
        Err(duplicates) => {
            for duplicate in &duplicates {
                eprintln!("oversized: duplicate subject key `{duplicate}`");
            }
            return duplicates.len();
        }
    };
    let recorded: shape::Measures = recorded_map
        .into_iter()
        .filter(|(subject, _)| !subject.starts_with(guest_names::MEASURE))
        .collect();
    let mut shrunk: shape::Measures = recorded
        .iter()
        .filter_map(|(subject, limit)| {
            Some((subject.clone(), (*oversized.get(subject)?).min(*limit)))
        })
        .collect();
    shape::first_baseline(oversized, &recorded, &mut shrunk);
    let departures = shape::compare(if request.update { &shrunk } else { &recorded }, oversized);
    if request.update && departures == 0 {
        let _ = fs::write(OVERSIZED, shape::render(oversized));
    }
    departures
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let request = match Request::parse(args) {
        Ok(request) => request,
        Err(error) => {
            eprintln!("quench-lint: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mut files = Vec::new();
    request
        .roots
        .iter()
        .for_each(|root| rust_files(Path::new(root), &mut files));
    files.sort();
    test_paths::declare(&files);
    let mut found = match scan(&files, request.packing) {
        Ok(found) => found,
        Err(error) => {
            eprintln!("quench-lint: cannot read {error}");
            return ExitCode::FAILURE;
        }
    };
    native_forms::scan(&files, &mut found.oversized);
    found.concepts.record(&mut found.oversized);
    if request.packing {
        line_packing::report(&found.packed);
    }
    let violations =
        found.repeated.report() + found.trees.report() + edge_seal::report(&found.sealed) + settle(&found.oversized, &request);
    report_violations(violations, files.len())
}

/// Prints the violation count to stderr; success when there are none.
fn report_violations(violations: usize, files: usize) -> ExitCode {
    if violations == 0 {
        return ExitCode::SUCCESS;
    }
    eprintln!("quench-lint: {violations} violations in {} files", files);
    ExitCode::FAILURE
}

#[test]
fn merging_preserves_file_order_and_adds_repository_totals() {
    let mut sites = BTreeMap::from([("body", vec!["a.rs"])]);
    merge_sites(&mut sites, BTreeMap::from([("body", vec!["b.rs", "c.rs"])]));
    assert_eq!(sites["body"], ["a.rs", "b.rs", "c.rs"]);

    let mut scan = Scan::default();
    for count in [2, 3] {
        let mut part = Scan::default();
        part.oversized.insert(fast_paths::TOTAL.into(), count);
        part.oversized.insert("file-lines a.rs".into(), count);
        scan.merge(part);
    }
    assert_eq!(scan.oversized[fast_paths::TOTAL], 5);
    assert_eq!(scan.oversized["file-lines a.rs"], 3);
}
