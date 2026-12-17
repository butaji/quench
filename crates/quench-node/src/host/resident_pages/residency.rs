//! The process's resident file pages, read from its resident-set counts, and the
//! collection-boundary release that waits for a new high of the resident set.

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use super::*;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use quench_stack::lazy::{Compute, SharedLazy};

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
    has_collection_release: std::sync::atomic::AtomicBool,
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) static NEW_HIGH: NewHigh = NewHigh {
    resident: std::sync::atomic::AtomicUsize::new(0),
    refaulted: std::sync::atomic::AtomicUsize::new(0),
    collections_since_release: std::sync::atomic::AtomicUsize::new(0),
    has_collection_release: std::sync::atomic::AtomicBool::new(false),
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

    pub(super) fn collection_released_now(&self) {
        use std::sync::atomic::Ordering::Relaxed;
        self.has_collection_release.store(true, Relaxed);
        self.collections_since_release.store(0, Relaxed);
    }

    pub(super) fn release_due(&self) -> bool {
        let Some(Residency { resident, file }) = residency() else {
            return false;
        };
        self.evaluate(resident, file)
    }

    pub(super) fn periodic_due(&self) -> bool {
        residency().is_some_and(|sample| self.evaluate_periodic(sample.resident, sample.file))
    }

    pub(super) fn evaluate(&self, resident: usize, file: usize) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        let since = self.collections_since_release.fetch_add(1, Relaxed) + 1;
        if since < REFAULT_BASELINE_COLLECTION {
            return false;
        }
        if since == REFAULT_BASELINE_COLLECTION {
            self.refaulted.store(file, Relaxed);
            return false;
        }
        let prev = self.resident.load(Relaxed);
        if resident < prev.saturating_add(NEW_HIGH_FILE_MARGIN_BYTES) {
            return false;
        }
        self.resident.store(resident, Relaxed);
        file >= self.refaulted.load(Relaxed) + NEW_HIGH_FILE_MARGIN_BYTES
    }

    pub(super) fn evaluate_periodic(&self, resident: usize, file: usize) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        if !file_pages_weigh_sample(resident, file) {
            return false;
        }
        if !self.has_collection_release.load(Relaxed) {
            return true;
        }
        self.collections_since_release.load(Relaxed) > REFAULT_BASELINE_COLLECTION
            && file
                >= self
                    .refaulted
                    .load(Relaxed)
                    .saturating_add(NEW_HIGH_FILE_MARGIN_BYTES)
    }
}

/// The process's own memory counts in pages, space-separated (proc(5)).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const STATM_PATH: &str = "/proc/self/statm";

/// Room for `STATM_PATH`'s seven decimal counts and their separators.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const STATM_BYTES: usize = 128;

/// Total and file-backed bytes from one observation of the process.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
struct Residency {
    resident: usize,
    file: usize,
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn residency() -> Option<Residency> {
    use std::os::unix::fs::FileExt;
    static STATM: SharedLazy<Compute<Option<std::fs::File>>> =
        SharedLazy::computed(|| std::fs::File::open(STATM_PATH).ok());
    let file = STATM.get(()).as_ref()?;
    let mut text = [0; STATM_BYTES];
    let length = file.read_at(&mut text, 0).ok()?;
    let mut counts = std::str::from_utf8(&text[..length])
        .ok()?
        .split_ascii_whitespace();
    counts.next()?; // virtual size
    let page = page_size();
    let mut bytes = || counts.next()?.parse::<usize>().ok()?.checked_mul(page);
    Some(Residency {
        resident: bytes()?,
        file: bytes()?,
    })
}

/// Resident file pages below this share (`1 / divisor`) of the resident set are not worth
/// releasing: a release saves at most their bytes and costs the refaults of the code the run
/// touches again. A run whose heap is a few megabytes keeps code at a large share (V8-v7, file
/// pages about 1.3-2 MB of 3-5 MB) and keeps releasing; a run whose heap dwarfs its code
/// (JetStream's tests, 20-160 MB) no longer refaults its working code tens of times per
/// iteration (web-ssr: about 80 releases and 21K refaults per iteration).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const FILE_PAGES_RELEASE_SHARE_DIVISOR: usize = 4;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn file_pages_weigh_sample(resident: usize, file: usize) -> bool {
    file >= resident.div_ceil(FILE_PAGES_RELEASE_SHARE_DIVISOR)
}

/// Whether the resident file pages are a large enough share of the resident set to release
/// (`FILE_PAGES_RELEASE_SHARE_DIVISOR`); `true` when either count cannot be read.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn file_pages_weigh() -> bool {
    residency().is_none_or(|sample| file_pages_weigh_sample(sample.resident, sample.file))
}

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    #[test]
    fn new_high_captures_baseline_before_firing_on_file_and_resident_growth() {
        let high = NewHigh {
            resident: AtomicUsize::new(0),
            refaulted: AtomicUsize::new(0),
            collections_since_release: AtomicUsize::new(0),
            has_collection_release: AtomicBool::new(false),
        };
        let mb = 1usize << 20;
        assert!(!high.evaluate(32 * mb, 3 * mb));
        assert!(!high.evaluate(32 * mb, 3 * mb));
        assert!(!high.evaluate(32 * mb, 3 * mb));
        assert!(!high.evaluate(32 * mb + NEW_HIGH_FILE_MARGIN_BYTES, 3 * mb));
        assert!(high.evaluate(33 * mb, 3 * mb + NEW_HIGH_FILE_MARGIN_BYTES));
        high.released_now();
        assert!(!high.evaluate(34 * mb, 4 * mb));
        assert!(!high.evaluate(34 * mb, 4 * mb));
        assert!(!high.evaluate(33 * mb, 4 * mb + NEW_HIGH_FILE_MARGIN_BYTES));
        assert!(high.evaluate(34 * mb, 4 * mb + NEW_HIGH_FILE_MARGIN_BYTES));
    }

    #[test]
    fn periodic_release_runs_once_before_baseline_then_requires_file_growth() {
        let high = NewHigh {
            resident: AtomicUsize::new(0),
            refaulted: AtomicUsize::new(0),
            collections_since_release: AtomicUsize::new(0),
            has_collection_release: AtomicBool::new(false),
        };
        let mb = 1usize << 20;
        assert!(high.evaluate_periodic(32 * mb, 10 * mb));
        high.collection_released_now();
        assert!(!high.evaluate(32 * mb, 8 * mb));
        assert!(!high.evaluate_periodic(32 * mb, 12 * mb));
        assert!(!high.evaluate(32 * mb, 8 * mb));
        assert!(!high.evaluate_periodic(32 * mb, 12 * mb));
        assert!(!high.evaluate(32 * mb, 8 * mb));
        assert!(!high.evaluate_periodic(32 * mb, 8 * mb));
        assert!(high.evaluate_periodic(32 * mb, 8 * mb + NEW_HIGH_FILE_MARGIN_BYTES));
    }
}
