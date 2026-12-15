//! The deferred releases of the tracked read-only file mappings, which the segments' releases
//! read.

use super::*;

/// The tracked read-only file mappings, released with the segments above.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) static TRACKED_MAPPINGS: std::sync::Mutex<TrackedMappings> =
    std::sync::Mutex::new(TrackedMappings {
        inside: Vec::new(),
        outside: Vec::new(),
        pending: Vec::new(),
        pending_bytes: 0,
    });

/// The tracked mappings, as start and length.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) struct TrackedMappings {
    pub(super) inside: Vec<(usize, usize)>,
    pub(super) outside: Vec<(usize, usize)>,
    /// Page ranges of tracked mappings read and not yet released (`release_tracked_bytes`),
    /// as start and end, and their bytes.
    pub(super) pending: Vec<(usize, usize)>,
    pub(super) pending_bytes: usize,
}

/// The ranges, and their bytes, `release_tracked_bytes` defers before releasing them all: a
/// release per decoded record was a call per function an npm package's run decodes (about
/// 6,000 for @babel/helper-module-transforms, x86_64 VM, 2026-10-22), while the deferred
/// pages stay resident no longer than this many more.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PENDING_RELEASE_RANGES: usize = 32;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PENDING_RELEASE_BYTES: usize = 256 << 10;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
impl TrackedMappings {
    fn contains(&self, start: usize, end: usize) -> bool {
        self.inside
            .iter()
            .chain(&self.outside)
            .any(|&(mapping, length)| mapping <= start && end <= mapping + length)
    }

    /// Releases the deferred ranges (`release_tracked_bytes`).
    fn release_pending(&mut self) {
        // Each pending range lies in a live mapping: unmapping one drops its ranges.
        for &(start, end) in &self.pending {
            discard_file_pages(start, end - start);
        }
        self.pending.clear();
        self.pending_bytes = 0;
    }
}

/// Releases the whole pages of `bytes` when they lie in a tracked mapping; other bytes are left
/// alone.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn release_tracked_bytes(bytes: &[u8]) {
    let page = page_size();
    release_tracked_range(
        (bytes.as_ptr() as usize).next_multiple_of(page),
        (bytes.as_ptr() as usize + bytes.len()) / page * page,
    );
}

/// A decoded deferred record's pages (`quench_runtime::set_record_read`), including the pages
/// it shares with its neighbours: records are mostly smaller than a page and decode in
/// call order, so whole pages would rarely clear; a neighbour still to decode refaults its
/// page from the file.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn release_read_record(bytes: &[u8]) {
    let page = page_size();
    let start = bytes.as_ptr() as usize / page * page;
    release_tracked_range(
        start,
        (bytes.as_ptr() as usize + bytes.len()).next_multiple_of(page),
    );
}

/// Defers releasing the tracked file pages `start..end` (page-aligned) with the others.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn release_tracked_range(start: usize, end: usize) {
    if start >= end {
        return;
    }
    // Held while releasing, so the mapping is not unmapped meanwhile.
    let Ok(mut mappings) = TRACKED_MAPPINGS.lock() else {
        return;
    };
    if !mappings.contains(start, end) {
        return;
    }
    // A read that continues the last deferred range, as a restore's sequential reads do,
    // extends it.
    match mappings.pending.last_mut() {
        Some(last) if last.0 <= end && start <= last.1 => {
            *last = (last.0.min(start), last.1.max(end))
        }
        _ => mappings.pending.push((start, end)),
    }
    mappings.pending_bytes += end - start;
    if mappings.pending.len() >= PENDING_RELEASE_RANGES
        || mappings.pending_bytes >= PENDING_RELEASE_BYTES
    {
        mappings.release_pending();
    }
}
