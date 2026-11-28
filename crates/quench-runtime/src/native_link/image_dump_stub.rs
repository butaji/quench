//! The image dump's non-Linux form: a dump reads and maps ELF state at fixed addresses
//! (`image_dump`), which only a Linux image has. Every entry here is the shape `image_dump`
//! has on Linux, so the staging code is one program on both.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The environment a Node image's dump run names its request in (`DumpRequest::parse`).
pub const DUMP_VARIABLE: &str = "QUENCH_IMAGE_DUMP";
/// The argument prefix a core image's dump run names its request in (`DumpRequest::from_arguments`).
pub const DUMP_ARGUMENT: &str = "--quench-image-dump=";

/// The static state a dump leaves out (`image_dump::UNDUMPED`); none is dumped here.
pub const UNDUMPED: &[&[&str]] = &[];

/// A run's dump request (`image_dump::DumpRequest`); read, never served, outside Linux.
#[derive(Debug)]
pub struct DumpRequest {
    path: PathBuf,
}

impl DumpRequest {
    /// `WAIT:PATH`, the value both the environment and the argument carry.
    pub fn parse(value: &str) -> Option<Self> {
        let (_, path) = value.split_once(':')?;
        Some(Self { path: PathBuf::from(path) })
    }

    /// The request an argument list names: `--quench-image-dump=WAIT:PATH`.
    pub fn from_arguments(arguments: impl IntoIterator<Item = String>) -> Option<Self> {
        arguments.into_iter().find_map(|argument| Self::parse(argument.strip_prefix(DUMP_ARGUMENT)?))
    }
}

/// A dump's pages (`image_dump::Dump`); never made here.
#[derive(Default)]
pub struct Dump {
    pub wait: u64,
    pub root: u64,
    pub fixed_next: u64,
    pub regions: Vec<(u64, u64, u64)>,
    pub runs: Vec<(u64, Vec<u8>, bool)>,
    pub statics: Vec<(u64, Vec<u8>)>,
    pub tls: Vec<(u64, Vec<u8>)>,
    pub foreign: Vec<(u64, u64, String)>,
}

impl Dump {
    /// The bytes of the pages the dump holds.
    pub fn page_bytes(&self) -> usize {
        self.runs.iter().map(|run| run.1.len()).sum()
    }

    /// The bytes of the runs a start maps from the image (the dump arena's), which stay lazy.
    pub fn arena_bytes(&self) -> usize {
        self.runs.iter().filter(|run| run.2).map(|run| run.1.len()).sum()
    }

    /// The bytes a start copies into anonymous reservations, plus the statics and TLS patches.
    pub fn copied_bytes(&self) -> usize {
        let runs: usize = self.runs.iter().filter(|run| !run.2).map(|run| run.1.len()).sum();
        runs + self.statics.iter().chain(&self.tls).map(|patch| patch.1.len()).sum::<usize>()
    }
}

/// The saved run this process dumps: none outside Linux.
pub fn requested_wait() -> Option<usize> {
    None
}

/// Starts the dump: nothing outside Linux.
pub fn begin(_: Option<DumpRequest>) {}

/// Ends the dump: never reached outside Linux (`requested_wait` names none).
pub fn write(_: usize, _: *mut u8) -> ! {
    panic!("image dumps are a Linux feature")
}

/// The dump `finish` makes: none outside Linux.
pub fn finish(
    _: &[u8], _: &[u8], _: &[(u64, u64)], _: &[(u64, u64)], _: &dyn Fn(u64, usize) -> Vec<u8>, _: &dyn Fn(u64, usize) -> Vec<u8>,
) -> Result<Dump, String> {
    Err("image dumps are a Linux feature".into())
}

/// Appends the dumps to an image: nothing outside Linux.
pub fn append(_: &Path, _: &[Dump]) -> Result<(), String> {
    Ok(())
}

/// The saved run's runtime, mapped from a dump: none outside Linux.
pub fn adopt(_: usize) -> Option<*mut u8> {
    None
}

/// Dumps each state of the linked image: none outside Linux.
pub fn dump_image(
    _: &Path, _: &Path, _: usize, _: &[&[&str]], _: &dyn Fn(&mut Command, usize, &Path),
) -> Result<Vec<(Dump, usize)>, String> {
    Err("image dumps are a Linux feature".into())
}

/// Runs `body` on the fixed-stack worker: none outside Linux, so it runs here.
pub fn run_on_fixed_stack<T: Send + 'static>(body: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    Some(body())
}
