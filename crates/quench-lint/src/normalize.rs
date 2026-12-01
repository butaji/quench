//! Rustfmt-normalised sources. Every measure runs on the code as rustfmt lays it out, so joining
//! statements onto one line, or splitting one over several, cannot move a function's or a file's
//! length (rule R-m): only a real split does. `#[rustfmt::skip]` is dropped before formatting, so
//! an item cannot opt out of the layout it is measured in.

use std::{
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
};

/// The one layout every measured source is put in: rustfmt's defaults for the workspace edition.
const RUSTFMT_ARGS: &[&str] = &["--edition", "2024", "--emit", "stdout", "--quiet"];
/// Attributes that would keep an item in its hand layout.
const SKIP_ATTRIBUTES: &[&str] = &["#![rustfmt::skip]", "#[rustfmt::skip]"];

/// Each file read and laid out by rustfmt, in order; formatted on all cores.
pub fn sources(paths: &[PathBuf]) -> Result<Vec<String>, String> {
    let workers = thread::available_parallelism().map_or(1, usize::from);
    let chunk = paths.len().div_ceil(workers).max(1);
    thread::scope(|scope| {
        let jobs: Vec<_> = paths.chunks(chunk).map(|part| scope.spawn(move || part.iter().map(read).collect::<Vec<_>>())).collect();
        jobs.into_iter().flat_map(|job| job.join().unwrap_or_else(|_| vec![Err("rustfmt worker panicked".to_owned())])).collect()
    })
}

/// One file, read and laid out.
fn read(path: &PathBuf) -> Result<String, String> {
    let file = path.display();
    let raw = std::fs::read_to_string(path).map_err(|error| format!("{file}: {error}"))?;
    layout(&unskipped(&raw)).map_err(|error| format!("{file}: rustfmt: {error}"))
}

/// `source` without the attributes that exempt items from formatting.
fn unskipped(source: &str) -> String {
    SKIP_ATTRIBUTES.iter().fold(source.to_owned(), |text, attribute| text.replace(attribute, ""))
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
    let output = child.wait_with_output().map_err(|error| error.to_string())?;
    writer.join().map_err(|_| "stdin writer panicked".to_owned())?.map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).lines().next().unwrap_or("failed").to_owned());
    }
    String::from_utf8(output.stdout).map_err(|error| error.to_string())
}
