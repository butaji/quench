//! Rustfmt-normalised sources. Every measure runs on the code as rustfmt lays it out, so joining
//! statements onto one line, or splitting one over several, cannot move a function's or a file's
//! length (rule R-m): only a real split does. `#[rustfmt::skip]` is dropped before formatting, so
//! an item cannot opt out of the layout it is measured in. Laid-out sources are cached under
//! `target/quench-lint-fmt`, keyed by a hash of the raw text and the rustfmt version, so a run
//! formats only the files that changed.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
};

/// The one layout every measured source is put in: rustfmt's defaults for the workspace edition.
const RUSTFMT_ARGS: &[&str] = &["--edition", "2024", "--emit", "stdout", "--quiet"];
/// Attributes that would keep an item in its hand layout.
const SKIP_ATTRIBUTES: &[&str] = &["#![rustfmt::skip]", "#[rustfmt::skip]"];
/// Where laid-out sources are kept between runs.
const CACHE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/quench-lint-fmt");

/// Each file read and laid out by rustfmt, in order; formatted on all cores.
pub fn sources(paths: &[PathBuf]) -> Result<Vec<String>, String> {
    let version = rustfmt_version()?;
    let version = version.as_str();
    let _ = std::fs::create_dir_all(CACHE);
    let workers = thread::available_parallelism().map_or(1, usize::from);
    let chunk = paths.len().div_ceil(workers).max(1);
    thread::scope(|scope| {
        let jobs: Vec<_> = paths
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .map(|path| read(path, version))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        jobs.into_iter()
            .flat_map(|job| {
                job.join()
                    .unwrap_or_else(|_| vec![Err("rustfmt worker panicked".to_owned())])
            })
            .collect()
    })
}

/// One file, read and laid out, from the cache when its text was laid out before.
fn read(path: &PathBuf, version: &str) -> Result<String, String> {
    let file = path.display();
    let raw = std::fs::read_to_string(path).map_err(|error| format!("{file}: {error}"))?;
    let cached = format!("{CACHE}/{:016x}.rs", key(version, &raw));
    if let Ok(laid_out) = std::fs::read_to_string(&cached) {
        return Ok(laid_out);
    }
    let laid_out = layout(&unskipped(&raw)).map_err(|error| format!("{file}: rustfmt: {error}"))?;
    let _ = std::fs::write(&cached, &laid_out);
    Ok(laid_out)
}

/// The rustfmt version, part of every cache key: another rustfmt may lay code out differently.
fn rustfmt_version() -> Result<String, String> {
    let output = Command::new("rustfmt")
        .arg("--version")
        .output()
        .map_err(|error| format!("rustfmt: {error}"))?;
    String::from_utf8(output.stdout).map_err(|error| error.to_string())
}

/// The cache key of `raw` laid out by rustfmt `version`: `DefaultHasher::new` is unkeyed, so the
/// key is the same from run to run.
fn key(version: &str, raw: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    (version, raw).hash(&mut hasher);
    hasher.finish()
}

/// `source` without the attributes that exempt items from formatting.
fn unskipped(source: &str) -> String {
    SKIP_ATTRIBUTES
        .iter()
        .fold(source.to_owned(), |text, attribute| {
            text.replace(attribute, "")
        })
}

/// `source` as rustfmt prints it.
fn layout(source: &str) -> Result<String, String> {
    let mut child = Command::new("rustfmt")
        .args(RUSTFMT_ARGS)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    let mut input = child.stdin.take().ok_or("no stdin")?;
    let text = source.to_owned();
    let writer = thread::spawn(move || input.write_all(text.as_bytes()));
    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    writer
        .join()
        .map_err(|_| "stdin writer panicked".to_owned())?
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr)
            .lines()
            .next()
            .unwrap_or("failed")
            .to_owned());
    }
    String::from_utf8(output.stdout).map_err(|error| error.to_string())
}
