//! The read-only file mappings the host makes after start-up, the tracked mappings released
//! with the segments (`map_read_only_file`): their reserved arena, deferred releases and the
//! tracking the releases read.

use super::touched::register_touched_pages_only;
use super::*;

/// Read-only file mappings the host made after start-up (compile-cache entries), released with
/// the segments above. They are mapped side by side in one reserved span (`Arena`), which a
/// release discards with one call: a run that maps hundreds of entries otherwise made a call
/// for each at every release (the chalk npm scenario, x86_64 VM, 2026-10-22: 21,900 madvise
/// calls in a 78 ms run).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) static TRACKED_MAPPINGS: std::sync::Mutex<TrackedMappings> =
    std::sync::Mutex::new(TrackedMappings {
        arena: None,
        inside: Vec::new(),
        outside: Vec::new(),
        pending: Vec::new(),
        pending_bytes: 0,
    });

/// The tracked mappings, as start and length: those in the arena and those mapped elsewhere
/// once it was full or could not be reserved.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) struct TrackedMappings {
    pub(super) arena: Option<Arena>,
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

/// Address space reserved inaccessible for the tracked mappings, filled from its start: a
/// mapping replaces reserved pages, and an unmapped one is reserved again, never reused.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) struct Arena {
    start: usize,
    end: usize,
    next: usize,
}

/// The arena's reserved address space. Reserving costs no memory, only addresses; a process
/// that maps more falls back to mapping each entry on its own.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const ARENA_BYTES: usize = 1 << 32;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
impl Arena {
    fn reserve() -> Option<Self> {
        // SAFETY: a fresh inaccessible anonymous reservation; nothing else uses its addresses.
        let start = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                ARENA_BYTES,
                libc::PROT_NONE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE,
                -1,
                0,
            )
        };
        (start != libc::MAP_FAILED).then(|| Self {
            start: start as usize,
            end: start as usize + ARENA_BYTES,
            next: start as usize,
        })
    }

    /// The span its mappings have taken, as start and length.
    pub(super) fn used(&self) -> (usize, usize) {
        (self.start, self.next - self.start)
    }

    fn holds(&self, address: usize) -> bool {
        (self.start..self.end).contains(&address)
    }
}

/// Maps `length` bytes of the open file `fd` read-only and private, a tracked mapping: faults
/// map only the touched page, and releases discard its pages. It lies in the arena while it has
/// room, elsewhere otherwise. None when mapping fails.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn map_read_only_file(fd: libc::c_int, length: usize) -> Option<usize> {
    let mut mappings = TRACKED_MAPPINGS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if mappings.arena.is_none() {
        mappings.arena = Arena::reserve();
    }
    let span = length.next_multiple_of(page_size());
    let slot = mappings
        .arena
        .as_ref()
        .filter(|arena| arena.end - arena.next >= span)
        .map(|arena| arena.next);
    let address = map_file_pages(fd, length, slot)?;
    register_touched_pages_only(address, length);
    track_mapping(&mut mappings, address, length, span, slot.is_some());
    Some(address)
}

/// Maps `length` bytes of `fd` read-only and private, over the arena pages at `slot` when it is
/// given and at an address the kernel picks otherwise; None when mapping fails.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn map_file_pages(fd: libc::c_int, length: usize, slot: Option<usize>) -> Option<usize> {
    // SAFETY: a read-only private mapping of an open file, either over reserved arena pages
    // nothing else uses or at an address the kernel picks.
    let address = unsafe {
        libc::mmap(
            slot.map_or(std::ptr::null_mut(), |slot| slot as *mut libc::c_void),
            length,
            libc::PROT_READ,
            libc::MAP_PRIVATE | if slot.is_some() { libc::MAP_FIXED } else { 0 },
            fd,
            0,
        )
    };
    if address == libc::MAP_FAILED {
        return None;
    }
    let address = address as usize;
    // A mapping aligned to a huge page maps a whole huge folio of a cached file on one fault
    // (a 5 MB startup snapshot was 4 MB resident after its records were first read).
    // SAFETY: advice on the live mapping just made; it changes only how faults map.
    unsafe {
        libc::madvise(address as *mut libc::c_void, length, libc::MADV_NOHUGEPAGE);
    }
    Some(address)
}

/// Records a new tracked mapping of `length` bytes at `address`: inside the arena, whose used span
/// grows by `span`, when `in_arena`, else outside it.
fn track_mapping(
    mappings: &mut TrackedMappings,
    address: usize,
    length: usize,
    span: usize,
    in_arena: bool,
) {
    match mappings.arena.as_mut().filter(|_| in_arena) {
        Some(arena) => {
            arena.next += span;
            mappings.inside.push((address, length));
        }
        None => mappings.outside.push((address, length)),
    }
}

/// Releases the whole pages of `bytes` when they lie in a mapping `map_read_only_file`
/// made; other bytes are left alone.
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

/// Unmaps a mapping `map_read_only_file` made, once no release can reach it.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn unmap_tracked_mapping(start: usize, length: usize) {
    let mut mappings = TRACKED_MAPPINGS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    mappings
        .inside
        .retain(|&mapping| mapping != (start, length));
    mappings
        .outside
        .retain(|&mapping| mapping != (start, length));
    // A deferred range of the mapping must not be released once its addresses are reused.
    mappings
        .pending
        .retain(|&(pending, _)| !(start..start + length).contains(&pending));
    let in_arena = mappings
        .arena
        .as_ref()
        .is_some_and(|arena| arena.holds(start));
    // SAFETY: the caller owns the mapping, and the held lock keeps releases off it. An arena
    // mapping's pages are reserved again, so the arena's used span stays wholly mapped.
    unsafe {
        if in_arena {
            libc::mmap(
                start as *mut libc::c_void,
                length,
                libc::PROT_NONE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE | libc::MAP_FIXED,
                -1,
                0,
            );
        } else {
            libc::munmap(start as *mut libc::c_void, length);
        }
    }
}
