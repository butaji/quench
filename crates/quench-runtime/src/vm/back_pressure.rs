//! The back-pressure controller shared by loop regions and lane bodies. Each weighs the runs since its last weighing
//! at every doubling of its entries (Lindy), so a phase change that makes its runs stop paying retires within one
//! doubling, and a paying one costs a compare per entry.

/// The entries and the measured total at a site's last weighing. Both are zero before the first one.
#[derive(Clone, Copy, Debug, Default)]
pub struct BackPressure {
    /// The entries counted at the last weighing.
    weighed_entries: u64,
    /// The measured total (iterations, completions) counted at the last weighing.
    weighed_total: u64,
}

impl BackPressure {
    /// Whether the entries reach the next weighing: at least `floor` entries, and at least double those of the last
    /// weighing. It is never due before one entry, so a window always has entries to divide by.
    #[inline]
    pub fn due(&self, entries: u64, floor: u64) -> bool {
        entries >= floor.max(self.weighed_entries.saturating_mul(2)).max(1)
    }

    /// The entries and the total since the last weighing, which `entries` and `total` become the baseline for.
    #[inline]
    pub fn window(&mut self, entries: u64, total: u64) -> (u64, u64) {
        let since = (
            entries.saturating_sub(self.weighed_entries),
            total.saturating_sub(self.weighed_total),
        );
        self.weighed_entries = entries;
        self.weighed_total = total;
        since
    }
}
