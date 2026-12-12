//! The JIT completeness census: counts, taken from the source tree, of what stands between the
//! tiers and "every opcode is the interpreter specialized". Each metric moves toward done in one
//! direction; `census.txt` holds the current values and no metric may move away from done.
//!
//! usage: quench-lint --census [--update-census | --against TREE_JSON]
//!
//! `census.txt` records the targets: a metric farther from done than its record prints a GAP line. Without
//! `--against`, any GAP fails. With `--against`, the census `--census` printed on another tree (the v2-merged tip
//! a push lands on, `tools/push-gate.sh`), a metric fails only when it moves away from done against that tree, so
//! every push shrinks or holds each count while the GAPs to the record stay in view, never raised.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use crate::census_metrics as extract;

mod table;
use table::METRICS;

const CENSUS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/census.txt");
pub const CENSUS_FLAG: &str = "--census";
const UPDATE_FLAG: &str = "--update-census";
const AGAINST_FLAG: &str = "--against";

/// Which way a metric moves as the JIT nears completeness.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Informational,
    Up,
    Down,
}

/// Where a metric's counts are read.
enum Source {
    /// A file that must exist.
    File(&'static str),
    /// Every Rust file under a directory, outside test paths, whose name contains one of the fragments (any when empty).
    Tree(&'static str, &'static [&'static str]),
    /// Every Rust file under a directory, outside test paths, but the files at the listed paths.
    Outside(&'static str, &'static [&'static str]),
}

/// How a source file yields its count.
#[derive(Clone, Copy)]
enum Extract {
    Syntax(fn(&syn::File) -> usize),
    Text(fn(&str) -> usize),
}

struct Metric {
    name: &'static str,
    direction: Direction,
    sources: &'static [Source],
    extract: Extract,
}

/// One metric's total and its per-file counts (files that count zero are left out).
struct Measurement {
    total: usize,
    files: BTreeMap<String, usize>,
}

fn rust_files_under(
    directory: &Path,
    fragments: &[&str],
    found: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let entries =
        fs::read_dir(directory).map_err(|error| format!("{}: {error}", directory.display()))?;
    for path in entries.flatten().map(|entry| entry.path()) {
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default();
        if path.is_dir() {
            rust_files_under(&path, fragments, found)?;
        } else if path.extension().is_some_and(|extension| extension == "rs")
            && !crate::test_paths::named_as_test(&path)
            && (fragments.is_empty() || fragments.iter().any(|fragment| stem.contains(fragment)))
        {
            found.push(path);
        }
    }
    Ok(())
}

fn source_files(sources: &[Source]) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    for source in sources {
        match source {
            Source::File(path) => found.push(PathBuf::from(path)),
            Source::Tree(directory, fragments) => {
                rust_files_under(Path::new(directory), fragments, &mut found)?
            }
            Source::Outside(directory, excluded) => {
                let mut under = Vec::new();
                rust_files_under(Path::new(directory), &[], &mut under)?;
                found.extend(
                    under
                        .into_iter()
                        .filter(|path| !excluded.iter().any(|home| path == Path::new(home))),
                );
            }
        }
    }
    found.sort();
    found.dedup();
    Ok(found)
}

fn count_file(path: &Path, how: Extract) -> Result<usize, String> {
    let name = path.display();
    let text = fs::read_to_string(path).map_err(|error| format!("{name}: {error}"))?;
    match how {
        Extract::Text(count) => Ok(count(&text)),
        Extract::Syntax(count) => syn::parse_file(&text)
            .map(|syntax| count(&syntax))
            .map_err(|error| format!("{name}:{}: {error}", error.span().start().line)),
    }
}

fn measure(metric: &Metric) -> Result<Measurement, String> {
    let mut files = BTreeMap::new();
    for path in source_files(metric.sources)? {
        let count = count_file(&path, metric.extract)?;
        if count > 0 {
            files.insert(path.display().to_string(), count);
        }
    }
    Ok(Measurement {
        total: files.values().sum(),
        files,
    })
}

fn measure_all() -> Result<Vec<(&'static Metric, Measurement)>, String> {
    METRICS
        .iter()
        .map(|metric| Ok((metric, measure(metric)?)))
        .collect()
}

/// A metric's JSON value: its total, or its total with the per-file counts of a multi-file metric.
fn json_value(metric: &Metric, found: &Measurement) -> String {
    if metric.sources.len() == 1 && !matches!(metric.sources[0], Source::Tree(..)) {
        return found.total.to_string();
    }
    let files: Vec<String> = found
        .files
        .iter()
        .map(|(file, count)| format!("\"{file}\":{count}"))
        .collect();
    format!(
        "{{\"total\":{},\"files\":{{{}}}}}",
        found.total,
        files.join(",")
    )
}

fn render_json(measured: &[(&Metric, Measurement)]) -> String {
    let fields: Vec<String> = measured
        .iter()
        .map(|(metric, found)| format!("\"{}\":{}", metric.name, json_value(metric, found)))
        .collect();
    format!("{{{}}}", fields.join(","))
}

fn render_baseline(measured: &[(&Metric, Measurement)]) -> String {
    measured
        .iter()
        .map(|(metric, found)| format!("{} {}\n", metric.name, found.total))
        .collect()
}

fn parse_baseline(text: &str) -> BTreeMap<String, usize> {
    text.lines()
        .filter_map(|line| {
            let (name, value) = line.split_once(' ')?;
            Some((name.to_string(), value.parse().ok()?))
        })
        .collect()
}

/// Whether `now` is farther from done than `recorded`.
fn regressed(direction: Direction, recorded: usize, now: usize) -> bool {
    match direction {
        Direction::Informational => false,
        Direction::Up => now < recorded,
        Direction::Down => now > recorded,
    }
}

/// Whether a metric fell to 0 from a recorded count: its scanner most likely reads nothing now (a source moved or
/// split away from what it names), which would pass as progress. A real fall to 0 is recorded by hand.
fn went_blind(recorded: usize, now: usize) -> bool {
    recorded > 0 && now == 0
}

/// The recorded metrics that moved away from done, or fell to 0 (`went_blind`), as messages; a metric with no record
/// is new.
fn regressions(
    recorded: &BTreeMap<String, usize>,
    measured: &[(&Metric, Measurement)],
) -> Vec<String> {
    measured
        .iter()
        .filter_map(|(metric, found)| {
            let before = *recorded.get(metric.name)?;
            if went_blind(before, found.total) {
                return Some(format!(
                    "census: {} fell to 0 from {before}: check that its sources still hold what it counts",
                    metric.name
                ));
            }
            regressed(metric.direction, before, found.total).then(|| {
                format!(
                    "census: {} moved away from done: {before} -> {}",
                    metric.name, found.total
                )
            })
        })
        .collect()
}

/// The totals of a census JSON (`render_json`): each metric's number, or the `total` of its per-file object.
fn parse_json_totals(text: &str) -> BTreeMap<String, usize> {
    METRICS
        .iter()
        .filter_map(|metric| {
            let key = format!("\"{}\":", metric.name);
            let rest = &text[text.find(&key)? + key.len()..];
            let rest = rest.strip_prefix("{\"total\":").unwrap_or(rest);
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            Some((metric.name.to_string(), digits.parse().ok()?))
        })
        .collect()
}

/// The metrics farther from done than `census.txt` records, as GAP lines.
fn gaps(recorded: &BTreeMap<String, usize>, measured: &[(&Metric, Measurement)]) -> Vec<String> {
    measured
        .iter()
        .filter_map(|(metric, found)| {
            let target = *recorded.get(metric.name)?;
            regressed(metric.direction, target, found.total)
                .then(|| format!("census GAP: {} {} (record {target})", metric.name, found.total))
        })
        .collect()
}

pub fn run(args: &[String]) -> ExitCode {
    let measured = match measure_all() {
        Ok(measured) => measured,
        Err(error) => {
            eprintln!("quench-lint: census cannot read {error}");
            return ExitCode::FAILURE;
        }
    };
    println!("{}", render_json(&measured));
    let recorded = parse_baseline(&fs::read_to_string(CENSUS).unwrap_or_default());
    gaps(&recorded, &measured).iter().for_each(|gap| eprintln!("{gap}"));
    let against = match args.iter().position(|arg| arg == AGAINST_FLAG) {
        None => recorded.clone(),
        Some(at) => match args.get(at + 1).map(fs::read_to_string) {
            Some(Ok(text)) => parse_json_totals(&text),
            _ => {
                eprintln!("quench-lint: {AGAINST_FLAG} needs a readable census JSON");
                return ExitCode::FAILURE;
            }
        },
    };
    let failures = regressions(&against, &measured);
    failures.iter().for_each(|message| eprintln!("{message}"));
    if !failures.is_empty() {
        return ExitCode::FAILURE;
    }
    if args.iter().any(|arg| arg == UPDATE_FLAG)
        && let Err(error) = fs::write(CENSUS, render_baseline(&measured))
    {
        eprintln!("quench-lint: cannot write {CENSUS}: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests;
