//! The process's resident file pages, read from its resident-set counts, and the
//! collection-boundary release that waits for a new high of the resident set.

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use super::*;

/// A collection boundary's release at a new high of the resident set. Resident code pages
/// count toward a run's peak only while the resident set is at its high: below it they cost
/// nothing, and at it the code touched since the last release (start-up's, the first calls',
/// the harness's) adds to the heap's high. So a collection that finds the resident set at a
/// new high releases the code when its file pages exceed what the run refaulted after the
/// last release (read at the second collection after it) by `NEW_HIGH_FILE_MARGIN_BYTES`: a
/// run whose heap stays below its high, or whose code is all working set, releases nothing
/// more. Collections are the run's own work clock, so the release follows allocation, not the
/// work-clock pace (`RUN_CODE_RELEASE_WORK`), which a run that peaks within its first 250 ms
/// of collections never reaches: JetStream 3's small tests peaked with their start-up code
/// resident (no-JIT, x86_64, 5 runs each, 2026-11-15, max RSS MB: Air 20.3 -> 18.3,
/// validatorjs 21.1 -> 18.8, Sunspider 29.0 -> 26.3, bigint-noble 19.3 -> 17.1, proxy-mobx
/// 17.2 -> 15.8, Babylon 16.1 -> 15.1, prismjs 20.4 -> 19.3, tsf 18.0 -> 16.9; V8-v7 regexp
/// 11.9 -> 11.2, navier-stokes 6.2 -> 5.9, other rows within 0.1; scores within noise).
/// Releasing at every second collection instead cost bigint-noble 15% of its score, and at
/// collections 1, 2, 4, 8 ... left prismjs's late peak with its working set resident.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) struct NewHigh {
    /// The largest resident set a collection boundary has seen.
    resident: std::sync::atomic::AtomicUsize,
    /// The file pages the run refaulted after the last release.
    refaulted: std::sync::atomic::AtomicUsize,
    collections_since_release: std::sync::atomic::AtomicUsize,
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) static NEW_HIGH: NewHigh = NewHigh {
    resident: std::sync::atomic::AtomicUsize::new(0),
    refaulted: std::sync::atomic::AtomicUsize::new(0),
    collections_since_release: std::sync::atomic::AtomicUsize::new(0),
};

/// File pages above those refaulted since the last release that make a release at a new high
/// worth its refaults (`NewHigh`). At 1 MiB V8-v7's runs, whose code is 1-2 MB, kept code
/// the paced release had dropped (earley-boyer 9.3 -> 10.2 MB without the pace).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const NEW_HIGH_FILE_MARGIN_BYTES: usize = 256 << 10;
/// The collection boundary whose file pages are the refault baseline of a release: the second
/// since the last one.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const REFAULT_BASELINE_COLLECTION: usize = 2;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
impl NewHigh {
    /// Restarts the count of collections since the last release (`release_due`).
    pub(super) fn released_now(&self) {
        self.collections_since_release
            .store(0, std::sync::atomic::Ordering::Relaxed);
    }
    pub(super) fn release_due(&self) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        let (Some(resident), Some(file)) = (
            resident_statm_bytes(STATM_RESIDENT_FIELD),
            resident_file_bytes(),
        ) else {
            return false;
        };
        // A collection boundary.
        if self.collections_since_release.fetch_add(1, Relaxed) + 1 == REFAULT_BASELINE_COLLECTION {
            self.refaulted.store(file, Relaxed);
        }
        if resident < self.resident.load(Relaxed) {
            return false;
        }
        self.resident.store(resident, Relaxed);
        file >= self.refaulted.load(Relaxed) + NEW_HIGH_FILE_MARGIN_BYTES
    }
}

/// The process's own memory counts in pages, space-separated (proc(5)).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const STATM_PATH: &str = "/proc/self/statm";

/// Room for `STATM_PATH`'s seven decimal counts and their separators.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const STATM_BYTES: usize = 128;

/// The field of `STATM_PATH` that counts resident file-backed (and shared) pages.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const STATM_RESIDENT_SHARED_FIELD: usize = 2;

/// The field of `STATM_PATH` that counts all resident pages.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const STATM_RESIDENT_FIELD: usize = 1;

/// The bytes of resident file-backed pages (`STATM_PATH`), read through one descriptor kept
/// open: a budget check runs at each paced compile phase.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn resident_file_bytes() -> Option<usize> {
    resident_statm_bytes(STATM_RESIDENT_SHARED_FIELD)
}

/// The bytes of `STATM_PATH`'s page count at `field`.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn resident_statm_bytes(field: usize) -> Option<usize> {
    use std::os::unix::fs::FileExt;
    static STATM: std::sync::OnceLock<Option<std::fs::File>> = std::sync::OnceLock::new();
    let file = STATM
        .get_or_init(|| std::fs::File::open(STATM_PATH).ok())
        .as_ref()?;
    let mut text = [0; STATM_BYTES];
    let length = file.read_at(&mut text, 0).ok()?;
    let pages = std::str::from_utf8(&text[..length])
        .ok()?
        .split_ascii_whitespace()
        .nth(field)?
        .parse::<usize>()
        .ok()?;
    pages.checked_mul(page_size())
}

/// Resident file pages below this share (`1 / divisor`) of the resident set are not worth
/// releasing: a release saves at most their bytes and costs the refaults of the code the run
/// touches again. A run whose heap is a few megabytes keeps code at a large share (V8-v7, file
/// pages about 1.3-2 MB of 3-5 MB) and keeps releasing; a run whose heap dwarfs its code
/// (JetStream's tests, 20-160 MB) no longer refaults its working code tens of times per
/// iteration (web-ssr: about 80 releases and 21K refaults per iteration).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const FILE_PAGES_RELEASE_SHARE_DIVISOR: usize = 4;

/// Whether the resident file pages are a large enough share of the resident set to release
/// (`FILE_PAGES_RELEASE_SHARE_DIVISOR`); `true` when either count cannot be read.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn file_pages_weigh() -> bool {
    match (
        resident_file_bytes(),
        resident_statm_bytes(STATM_RESIDENT_FIELD),
    ) {
        (Some(file), Some(resident)) => file * FILE_PAGES_RELEASE_SHARE_DIVISOR >= resident,
        _ => true,
    }
}
