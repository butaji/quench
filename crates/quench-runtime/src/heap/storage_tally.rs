//! The storage census: narrow-form tallies of the live containers, for QUENCH_TRACE=storage-census.

use super::*;

/// The bytes a narrow value saves: an 8-byte value takes 4 bytes in a container that is narrow whole.
pub(super) const BYTES_SAVED_PER_NARROW_VALUE: usize = 4;
/// Words a map entry takes beside its key and value: a key and a value, both one word.
pub(super) const MAP_WORDS_PER_ENTRY: usize = 2;
/// The reasons a property vector is not narrow, as `StorageCensus::reasons` counts them: some
/// value is not narrow, every value is but the class is not smaller, or it would be smaller.
pub(super) const CENSUS_REASONS: usize = 3;
pub(super) const REASON_WIDE: usize = 0;
pub(super) const REASON_ELIGIBLE: usize = 1;
pub(super) const REASON_SAME_CLASS: usize = 2;
/// `/proc/self/statm` counts pages of this many kilobytes.
pub(super) const RSS_PAGE_KB: usize = 4;

/// The resident set of this process from `/proc/self/statm`, in KB; zero where it is unreadable.
#[inline]
pub(super) fn resident_set_kb() -> usize {
    std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|statm| statm.split_whitespace().nth(1)?.parse::<usize>().ok())
        .map_or(0, |pages| pages * RSS_PAGE_KB)
}

/// The narrow-form tally of one kind of container for `trace_storage_census`.
#[derive(Default)]
pub(super) struct Tally {
    pub(super) containers: usize,
    pub(super) values: usize,
    pub(super) narrow: usize,
    pub(super) words: usize,
}

impl Tally {
    #[inline]
    pub(super) fn take(&mut self, values: impl Iterator<Item = Value>) {
        self.containers += 1;
        for value in values {
            self.values += 1;
            if value.to_narrow().is_some() {
                self.narrow += 1;
            }
        }
    }

    pub(super) fn line(&self, name: &str) -> String {
        format!(
            "{name}={}/{}n/{}w/{}c save={}KB",
            self.values,
            self.narrow,
            self.words,
            self.containers,
            self.narrow_savings() / 1024
        )
    }

    #[inline]
    pub(super) fn narrow_savings(&self) -> usize {
        self.narrow * BYTES_SAVED_PER_NARROW_VALUE
    }
}

/// What `trace_storage_census` tallies over the live containers.
#[derive(Default)]
pub(super) struct StorageCensus {
    pub(super) own: Tally,
    pub(super) elements: Tally,
    pub(super) maps: Tally,
    pub(super) sets: Tally,
    pub(super) environments: Tally,
    pub(super) runs_narrow: usize,
    pub(super) reasons: [(usize, usize); CENSUS_REASONS],
    pub(super) objects: usize,
    pub(super) arrays: usize,
    pub(super) functions: usize,
    pub(super) cells: usize,
    pub(super) map_bytes: usize,
}

impl Heap {
    /// `QUENCH_TRACE=storage-census`: per container, the live 8-byte values and how many have a
    /// narrow form (`Value::to_narrow`), the bytes that 4-byte storage would save, and the
    /// record counts beside them, after a full collection. One line, in KB where sized.
    #[cold]
    #[inline(never)]
    pub(super) fn trace_storage_census(&self) {
        let census = self.census_containers();
        let (strings, string_bytes) = self.census_strings();
        let kinds = self.census_kinds_text();
        eprintln!(
            "storage census strings={strings} string_bytes={}KB slot_bytes={} cells[{kinds}]",
            string_bytes / 1024,
            std::mem::size_of::<Slot>()
        );
        eprintln!(
            "storage census reasons: wide={:?} eligible={:?} same_class={:?}",
            census.reasons[0], census.reasons[1], census.reasons[2]
        );
        self.print_census_records(&census);
    }

    /// The live cells per kind as `kind:count/KB` entries, joined by commas.
    #[inline]
    pub(super) fn census_kinds_text(&self) -> String {
        self.census_cell_kinds()
            .iter()
            .map(|(kind, (count, bytes))| format!("{kind}:{count}/{}KB", bytes / 1024))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// The record counts, arena words and container tallies of `trace_storage_census`.
    pub(super) fn print_census_records(&self, census: &StorageCensus) {
        let rss_kb = resident_set_kb();
        let total = census.own.narrow_savings()
            + census.elements.narrow_savings()
            + census.maps.narrow_savings()
            + census.sets.narrow_savings();
        eprintln!(
            "storage census: rss_kb={rss_kb} records objects={objects} arrays={arrays} functions={functions} cells={cells} arena_words={} {} narrow_runs={runs_narrow} {} {} {} envs={}/{}c map_set_payload={}KB save_total={}KB",
            self.properties.resident_words(),
            census.own.line("own"),
            census.elements.line("elements"),
            census.maps.line("map"),
            census.sets.line("set"),
            census.environments.values,
            census.environments.containers,
            census.map_bytes / 1024,
            total / 1024,
            objects = census.objects,
            arrays = census.arrays,
            functions = census.functions,
            cells = census.cells,
            runs_narrow = census.runs_narrow,
        );
    }

    /// Tallies the live environments for `trace_storage_census`: their count and their slots.
    #[inline]
    pub(super) fn census_environments(&self, census: &mut StorageCensus) {
        self.environment_records.for_each_live(|_, environment| {
            census.environments.containers += 1;
            census.environments.values += environment.slots.len();
            census.environments.words += environment.slots.len();
        });
    }

    /// The live strings and the bytes of their units, each shared storage counted once.
    pub(super) fn census_strings(&self) -> (usize, usize) {
        let (mut strings, mut string_bytes) = (0usize, 0usize);
        let mut seen = rustc_hash::FxHashSet::default();
        self.string_records.for_each_live(|_, string| {
            strings += 1;
            let ((unit_address, unit_bytes), host) = string.memory_parts();
            if unit_bytes > 0 && seen.insert(unit_address) {
                string_bytes += unit_bytes;
            }
            if let Some((address, bytes)) = host {
                if seen.insert(address) {
                    string_bytes += bytes;
                }
            }
        });
        (strings, string_bytes)
    }
}
