//! Atomic ELF publication with writeback folio eviction on Linux.

use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

/// One Linux fault-around window (64 KiB) for bounded copy writes.
const WRITE_CHUNK_BYTES: usize = 64 * 1024;
const EXIT_USAGE: i32 = 2;
const EXIT_FAILURE: i32 = 1;

/// Handles `--publish-image <src> <dst> <staging>`, exiting if `--publish-image` was requested.
pub fn run_publish_cli(args: &mut impl Iterator<Item = OsString>) {
    let source = args.next().map(PathBuf::from).expect("publish-image source");
    let destination = args.next().map(PathBuf::from).expect("publish-image destination");
    let staging = args.next().map(PathBuf::from).expect("publish-image staging path");
    if args.next().is_some() {
        eprintln!("publish-image: unexpected extra argument");
        std::process::exit(EXIT_USAGE);
    }
    match publish_image(&source, &destination, &staging) {
        Ok(()) => std::process::exit(0),
        Err(error) => {
            eprintln!("publish-image: {error}");
            std::process::exit(EXIT_FAILURE);
        }
    }
}

#[cfg(target_os = "linux")]
fn evict_page_cache(file: &File) {
    use std::os::fd::AsRawFd;
    const POSIX_FADV_DONTNEED: i32 = 4;
    unsafe extern "C" {
        fn posix_fadvise(fd: i32, offset: i64, len: i64, advice: i32) -> i32;
    }
    // SAFETY: best-effort hint to drop writeback large folios after syncing the new ELF.
    unsafe {
        let _ = posix_fadvise(file.as_raw_fd(), 0, 0, POSIX_FADV_DONTNEED);
    }
}

#[cfg(not(target_os = "linux"))]
fn evict_page_cache(_: &File) {}

fn copy_verified(input: &mut File, output: &mut File, expected_len: u64) -> io::Result<()> {
    let mut buffer = [0u8; WRITE_CHUNK_BYTES];
    let mut copied = 0u64;
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        output.write_all(&buffer[..count])?;
        copied += count as u64;
    }
    if copied != expected_len {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "source changed during publication"));
    }
    Ok(())
}

/// Publishes one linked executable with bounded writes, preserving its exact bytes and mode.
/// Large sequential writes create order-4 page-cache folios; syncing and evicting them on Linux
/// drops them so cold faults bring back order-0 pages under `MADV_RANDOM`.
/// `staging` must be unique and share a directory with `destination`, so rename is atomic.
pub fn publish_image(source: &Path, destination: &Path, staging: &Path) -> io::Result<()> {
    if source == destination || source == staging || destination == staging
        || destination.parent() != staging.parent()
    {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid publication paths"));
    }
    let mut input = File::open(source)?;
    let metadata = input.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "source is not a regular file"));
    }
    let permissions = metadata.permissions();
    let mut output = OpenOptions::new().write(true).create_new(true).open(staging)?;
    copy_verified(&mut input, &mut output, metadata.len())?;
    output.flush()?;
    output.sync_all()?;
    evict_page_cache(&output);
    output.set_permissions(permissions)?;
    drop(output);
    fs::rename(staging, destination)
}
